#include "internal.hxx"
#include <BRepBndLib.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <Bnd_Box.hxx>
#include <STEPConstruct_Assembly.hxx>
#include <STEPControl_ActorRead.hxx>
#include <StepShape_ContextDependentShapeRepresentation.hxx>
#include <StepRepr_ProductDefinitionShape.hxx>
#include <StepRepr_ShapeRepresentationRelationship.hxx>
#include <STEPControl_Reader.hxx>
#include <Standard_Failure.hxx>
#include <StepBasic_Product.hxx>
#include <StepBasic_ProductDefinition.hxx>
#include <StepBasic_ProductDefinitionFormation.hxx>
#include <StepRepr_NextAssemblyUsageOccurrence.hxx>
#include <map>
#include <chrono>
#include <StepData_StepModel.hxx>
#include <TopoDS_Iterator.hxx>
#include <TransferBRep.hxx>
#include <Transfer_TransientProcess.hxx>
#include <XSControl_TransferReader.hxx>
#include <XSControl_WorkSession.hxx>
#include <unordered_map>
#include <cstdint>

// Read product metadata only. A product definition and a transferred solid
// are different namespaces: a product can contain zero, one or many solids.
Data productTree(const char *path) {
  STEPControl_Reader reader;
  check(reader.ReadFile(path) == IFSelect_RetDone, "STEP read failed");
  auto model = reader.StepModel();
  Data data;
  for (int i = 1; i <= model->NbEntities(); ++i) {
    const auto ent = model->Value(i);
    auto def = occ::handle<StepBasic_ProductDefinition>::DownCast(ent);
    auto link = occ::handle<StepRepr_NextAssemblyUsageOccurrence>::DownCast(ent);
    if (def.IsNull() && link.IsNull())
      continue;
    const int id = model->IdentLabel(ent);
    check(id > 0, "missing STEP entity label");
    int parent = 0, child = 0;
    occ::handle<TCollection_HAsciiString> name;
    if (!def.IsNull()) {
      if (!def->Formation().IsNull() && !def->Formation()->OfProduct().IsNull())
        name = def->Formation()->OfProduct()->Name();
    } else {
      check(!link->RelatingProductDefinition().IsNull() &&
            !link->RelatedProductDefinition().IsNull(), "unresolved STEP product link");
      parent = model->IdentLabel(link->RelatingProductDefinition());
      child = model->IdentLabel(link->RelatedProductDefinition());
      check(parent > 0 && child > 0, "missing product definition label");
      name = link->Name();
    }
    const int len = name.IsNull() ? 0 : std::min(name->Length(), 512);
    data.insert(data.end(), {double(id),double(parent),double(child),double(len)});
    for (int j=0;j<len;++j)
      data.push_back(static_cast<unsigned char>(name->ToCString()[j]));
  }
  return data;
}

// Keep the occurrence tree separate from the strict, deduplicated solid map.
// Iterator accumulates parent locations. Never descend into a solid's shells.
struct Catalog {
  struct Entry {
    TopoDS_Shape body;
    Data path;
    std::string name;
    uint32_t definition;
  };
  std::vector<Entry> entries;
  std::map<std::pair<const TopoDS_TShape*,TopAbs_Orientation>,uint32_t> definitions;
  std::unordered_map<const TopoDS_TShape *, std::string> names;


  void collect(const TopoDS_Shape &s, Data &path) {
    check(path.size() <= 32,
          "reference hierarchy exceeds 32 levels");
    if ((s.ShapeType() == TopAbs_COMPOUND || s.ShapeType() == TopAbs_COMPSOLID) &&
        s.NbChildren()) {
      path.push_back(0);
      for (TopoDS_Iterator it(s); it.More(); it.Next()) {
        ++path.back();
        collect(it.Value(), path);
      }
      path.pop_back();
      return;
    }
    check(entries.size() < UINT32_MAX, "reference occurrence index overflow");
    auto name = names.find(s.TShape().get());
    const auto &tr = s.Location().Transformation();
    // Keep reflections and non-unit scale attached to an unshared body.
    uint32_t id = 0;
    if (!tr.IsNegative() && tr.ScaleFactor() == 1.) {
      id = definitions.emplace(std::make_pair(s.TShape().get(), s.Orientation()),
                               uint32_t(entries.size()+1)).first->second;
    }
    entries.push_back({s, path, name == names.end() ? "" : name->second, id});
  }
};

// Only look up products in the model already transferred by STEPControl.
// Do not resolve references to other files or guess names from entity order.
static void products(STEPControl_Reader &reader, Catalog &catalog) {
  const auto model = reader.StepModel();
  const auto transfer = reader.WS()->TransferReader()->TransientProcess();
  for (int i = 1; i <= model->NbEntities(); ++i) {
    auto def = occ::handle<StepBasic_ProductDefinition>::DownCast(model->Value(i));
    if (def.IsNull() || def->Formation().IsNull())
      continue;
    const auto product = def->Formation()->OfProduct();
    if (product.IsNull() || product->Name().IsNull() || product->Name()->Length() > 512)
      continue;
    try {
      auto result = TransferBRep::ShapeResult(transfer, def);
      if (!result.IsNull()) {
        auto label = product->Name()->ToCString();
        auto [pos, fresh] = catalog.names.emplace(result.TShape().get(), label);
        if (!fresh && pos->second != label)
          pos->second.clear(); // ambiguous product
      }
    } catch (const Standard_Failure &) {
      // Optional metadata cannot invalidate unrelated geometry.
    }
  }
}

Data readReference(Shape &result, const char *path, bool step, bool profile) {
  using Clock=std::chrono::steady_clock;
  auto start=Clock::now(),parsed=start,converted=start;
  auto catalog = std::make_shared<Catalog>();
  int roots = 1, transferred = 1;
  if (step) {
    STEPControl_Reader reader;
    check(reader.ReadFile(path) == IFSelect_RetDone, "STEP read failed");
    parsed=Clock::now();
    roots = reader.NbRootsForTransfer();
    transferred = reader.TransferRoots();
    check(transferred > 0, "STEP transfer failed");
    result.body = reader.OneShape();
    converted=Clock::now();
    products(reader, *catalog);
  } else {
    BRep_Builder builder;
    check(BRepTools::Read(result.body, path, builder), "BREP read failed");
    parsed=converted=Clock::now();
  }
  check(!result.body.IsNull(), "empty reference");
  Data indices;
  catalog->collect(result.body, indices);
  catalog->names.clear();
  result.catalog = catalog;
  Data counts{double(catalog->entries.size()), double(roots), double(transferred)};
  if (profile) {
    using Ms=std::chrono::duration<double,std::milli>;
    counts.insert(counts.end(), {Ms(parsed-start).count(),Ms(converted-parsed).count(),
      Ms(Clock::now()-converted).count(),double(catalog->definitions.size())});
  }
  return counts;
}

// Bound expansion of shared topology before bounds, validation and booleans.
static bool withinBudget(const TopoDS_Shape &s, int &remaining, int depth) {
  if (--remaining < 0 || depth > 32)
    return false;
  for (TopoDS_Iterator it(s, false, false); it.More(); it.Next())
    if (!withinBudget(it.Value(), remaining, depth + 1))
      return false;
  return true;
}

Data referenceMember(const Shape &file, double index, Shape &out, bool local, bool definition) {
  check(file.catalog && index >= 1 && index <= file.catalog->entries.size() &&
            index == std::floor(index), "invalid reference index");
  const auto &entry = file.catalog->entries[size_t(index) - 1];
  out.body = entry.body;
  Data data{double(out.body.ShapeType())};
  auto transform = out.body.Location().Transformation();
  for (int row = 1; row <= 3; ++row)
    for (int col = 1; col <= 4; ++col)
      data.push_back(transform.Value(row, col));
  int budget = 50000;
  bool bounded = withinBudget(out.body, budget, 0);
  data.push_back(bounded ? 1 : 0);
  Bnd_Box box;
  if (local && entry.definition)
    out.body.Location(TopLoc_Location());
  if (bounded && !local) {
    try {
      BRepBndLib::AddOptimal(out.body, box, false, false);
    } catch (const Standard_Failure &) {
      box.SetVoid();
    }
  }
  bool finite = !box.IsVoid() && !box.IsOpen();
  data.push_back(finite ? 1 : 0);
  if (finite) {
    double a, b, c, x, y, z;
    box.Get(a, b, c, x, y, z);
    data.insert(data.end(), {a, b, c, x, y, z});
  }
  if (definition) data.push_back(double(entry.definition));
  data.push_back(double(entry.path.size()));
  data.insert(data.end(), entry.path.begin(), entry.path.end());
  for (unsigned char ch : entry.name)
    data.push_back(ch);
  return data;
}

// Path components are STEP #labels, not entity ordinals or transferred indices.
// Only a continuous root -> usage -> usage path is accepted. Use OCCT's own
// unit-aware placement conversion, including reversed representation links.
Data readNode(Shape &result, const char *path, const Data &ids) {
  STEPControl_Reader reader;
  DESTEP_Parameters params;
  params.ReadRootTransformation = ids.size() == 1;
  check(reader.ReadFile(path, params) == IFSelect_RetDone, "STEP read failed");
  const auto model = reader.StepModel();
  using Usage = occ::handle<StepRepr_NextAssemblyUsageOccurrence>;
  using Relation = occ::handle<StepShape_ContextDependentShapeRepresentation>;
  using Product = occ::handle<StepBasic_ProductDefinition>;
  std::map<int,Usage> links;
  std::map<int,std::vector<Relation>> contexts;
  Product root;
  for (int i=1;i<=reader.NbRootsForTransfer();++i) {
    const auto entity=reader.RootForTransfer(i);
    if (model->IdentLabel(entity)==ids.front())
      root=Product::DownCast(entity);
  }
  check(!root.IsNull(),"path must start with a STEP product root");
  for (int i=1;i<=model->NbEntities();++i) {
    const auto entity=model->Value(i);
    auto link=Usage::DownCast(entity);
    if (!link.IsNull())
      check(links.emplace(model->IdentLabel(link),link).second,"ambiguous STEP usage");
    auto context=Relation::DownCast(entity);
    if (context.IsNull() || context->RepresentedProductRelation().IsNull()) continue;
    const auto usage=Usage::DownCast(context->RepresentedProductRelation()->Definition().ProductDefinitionRelationship());
    if (!usage.IsNull()) contexts[model->IdentLabel(usage)].push_back(context);
  }
  auto product=root;
  std::vector<Usage> chain;
  std::set<const StepBasic_ProductDefinition*> visited{root.get()};
  bool direct=true;
  for (size_t j=1;j<ids.size();++j) {
    check(ids[j]>0 && ids[j]<=INT32_MAX && ids[j]==std::floor(ids[j]),"invalid STEP label");
    const auto id=int(ids[j]);
    auto usage=links[id];
    check(!usage.IsNull() && usage->RelatingProductDefinition()==product,
          "disconnected STEP usage path");
    product=usage->RelatedProductDefinition();
    check(!product.IsNull() && visited.insert(product.get()).second,"unresolved or cyclic STEP path");
    chain.push_back(usage);
    const auto &relations=contexts[id];
    if (relations.size()!=1 || relations.front()->RepresentationRelation().IsNull()) direct=false;
  }
  // Transfer the usage itself, not the child product by name or ordinal.
  // This delegates its representation selection and local placement to the
  // same OCCT code as TransferRoots, even for multi-solid products.
  if (direct && (chain.empty() ? reader.TransferEntity(root)
                                : reader.TransferEntity(chain.back()))) {
    auto body=reader.OneShape();
    if (!chain.empty()) chain.pop_back();
    auto tp=reader.WS()->MapReader();
    STEPControl_ActorRead actor(model);
    StepData_Factors factors;
    factors.SetCascadeUnit(model->LocalLengthUnit());
    for (auto it=chain.rbegin();it!=chain.rend();++it) {
      auto rel=contexts.at(model->IdentLabel(*it)).front();
      auto rr=rel->RepresentationRelation();
      if (rr->Rep1().IsNull() || rr->Rep2().IsNull()) { direct=false; break; }
      gp_Trsf transform;
      // False may mean identity OR an unresolvable transformation. Don't
      // assume identity: recover the placement from bound full-transfer shapes.
      if (!actor.ComputeSRRWT(rr,tp,transform,factors)) { direct=false; break; }
      if (STEPConstruct_Assembly::CheckSRRReversesNAUO(tp->Graph(),rel)) transform.Invert();
      body.Move(TopLoc_Location(transform));
    }
    if (direct) result.body=body;
  }
  if (result.body.IsNull()) {
    // A full transfer may know about non-standard relationship mappings.
    // Use only bound results; no ordinal/name/box-based fallback.
    STEPControl_Reader full;
    check(full.ReadFile(path)==IFSelect_RetDone && full.TransferRoots()>0,"STEP transfer failed");
    auto m=full.StepModel(); auto tp=full.WS()->MapReader();
    std::map<int,occ::handle<Standard_Transient>> selected;
    std::set<int> wanted;
    for (double id:ids) wanted.insert(int(id));
    for (int i=1;i<=m->NbEntities();++i) {
      const auto e=m->Value(i);
      if (!e->IsKind(STANDARD_TYPE(StepRepr_NextAssemblyUsageOccurrence)) &&
          !e->IsKind(STANDARD_TYPE(StepBasic_ProductDefinition))) continue;
      const int key=m->IdentLabel(e);
      if (wanted.count(key)) selected[key]=e;
    }
    check(selected.size()==ids.size(),"unmapped STEP path");
    result.body=TransferBRep::ShapeResult(tp,selected.at(int(ids.back())));
    check(!result.body.IsNull(),"no bound STEP node");
    for (size_t j=ids.size()-1;j>1;--j) {
      const auto link=Usage::DownCast(selected.at(int(ids[j-1])));
      check(!link.IsNull(),"unmapped STEP usage");
      auto world=TransferBRep::ShapeResult(tp,link);
      auto local=TransferBRep::ShapeResult(tp,link->RelatedProductDefinition());
      check(!world.IsNull() && !local.IsNull() && world.IsPartner(local) &&
            world.Orientation()==local.Orientation(),"ambiguous parent placement");
      result.body.Move(world.Location()*local.Location().Inverted());
    }
  }
  auto catalog=std::make_shared<Catalog>();
  Data indices;
  catalog->collect(result.body,indices);
  result.catalog=catalog;
  return {double(catalog->entries.size()),1.,1.};
}
