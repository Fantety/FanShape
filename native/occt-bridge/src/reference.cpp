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
#include <StepShape_ShapeDefinitionRepresentation.hxx>
#include <StepShape_TopologicalRepresentationItem.hxx>
#include <StepShape_NonManifoldSurfaceShapeRepresentation.hxx>
#include <StepShape_ManifoldSolidBrep.hxx>
#include <StepShape_AdvancedBrepShapeRepresentation.hxx>
#include <StepGeom_BSplineSurface.hxx>
#include <StepGeom_BSplineCurve.hxx>
#include <StepShape_ManifoldSurfaceShapeRepresentation.hxx>
#include <StepRepr_MappedItem.hxx>
#include <StepRepr_ShapeRepresentationRelationshipWithTransformation.hxx>
#include <TransferBRep_ShapeBinder.hxx>
#include <Interface_Graph.hxx>
#include <Interface_EntityIterator.hxx>
#include <NCollection_HSequence.hxx>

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

Data readReference(Shape &result, const char *path, bool step, bool profile, bool entities) {
  using Clock=std::chrono::steady_clock;
  auto start=Clock::now(),parsed=start,converted=start;
  auto catalog = std::make_shared<Catalog>();
  int roots = 1, transferred = 1, parsedEntities = 0;
  if (step) {
    STEPControl_Reader reader;
    check(reader.ReadFile(path) == IFSelect_RetDone, "STEP read failed");
    parsed=Clock::now();
    parsedEntities=reader.StepModel()->NbEntities();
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
  if (profile && entities && step) counts.push_back(parsedEntities);
  return counts;
}

// A strict read has already built a location-sensitive TopExp solid map.
// Preserve its order and de-duplication exactly, including when its source
// was a restored binary aggregate. Never enumerate reference occurrences here.
Data strictCatalog(Shape &result, const Shape &source) {
  check(source.strictMembers && !source.body.IsNull(), "missing strict solid map");
  auto catalog = std::make_shared<Catalog>();
  catalog->entries.reserve(source.strictMembers->size());
  Data path;
  for (const auto &solid : *source.strictMembers) {
    check(solid.ShapeType() == TopAbs_SOLID, Status::Topology, "invalid strict member");
    catalog->collect(solid, path);
  }
  // Singletons retain their original world-space integration. Only a
  // repeated oriented TShape is worth factoring into a local definition.
  std::vector<unsigned> uses(catalog->entries.size() + 1);
  for (const auto &entry : catalog->entries)
    ++uses[entry.definition];
  for (auto &entry : catalog->entries) {
    if (uses[entry.definition] == 1)
      entry.definition = 0;
  }
  result.body = source.body;
  result.catalog = catalog;
  return {double(catalog->entries.size()), 1., 1.};
}

// One reader per *process*. OCCT 8.0.2's STEP actor still has process-wide
// state. A partition only translates definitions in local coordinates;
// the primary reader remains responsible for every usage and root transform.
struct StepSession {
  STEPControl_Reader reader;
  using Product = occ::handle<StepBasic_ProductDefinition>;
  std::vector<std::vector<occ::handle<Standard_Transient>>> batches;
  std::chrono::steady_clock::time_point started;
  bool joined = false;
};

// Reconstruct the same deterministic plan from the immutable snapshot on all
// readers. Never use product names, numeric proximity or bbox equivalence.
static void partitionProducts(StepSession &session, int readers) {
  using Entity = occ::handle<Standard_Transient>;
  using Product = StepSession::Product;
  auto &reader = session.reader;
  const auto model = reader.StepModel();
  const auto &graph = reader.WS()->Graph();
  std::set<int> parents, children, roots;
  std::map<int, Product> products;
  std::map<int, std::vector<Entity>> reps;
  std::map<int, std::vector<Entity>> related;
  auto id = [&](const Entity &e) {
    check(!e.IsNull(), "unresolved product representation");
    int value = model->IdentLabel(e);
    check(value > 0, "unlabelled STEP product");
    return value;
  };
  for (int r = 1; r <= reader.NbRootsForTransfer(); ++r)
    roots.insert(id(reader.RootForTransfer(r)));
  for (int i = 1; i <= model->NbEntities(); ++i) {
    const auto e = model->Value(i);
    check(!e.IsNull(), "unresolved STEP entity");
    if (auto pd = Product::DownCast(e); !pd.IsNull()) {
      check(products.emplace(id(pd), pd).second, "ambiguous product");
    } else if (auto link = occ::handle<StepRepr_NextAssemblyUsageOccurrence>::DownCast(e);
               !link.IsNull()) {
      parents.insert(id(link->RelatingProductDefinition()));
      children.insert(id(link->RelatedProductDefinition()));
    } else if (auto sdr = occ::handle<StepShape_ShapeDefinitionRepresentation>::DownCast(e);
               !sdr.IsNull()) {
      auto property = sdr->Definition().PropertyDefinition();
      if (property.IsNull())
        continue;
      auto owner = property->Definition().ProductDefinition();
      if (!owner.IsNull())
        reps[id(owner)].push_back(sdr->UsedRepresentation());
    } else if (auto rel = occ::handle<StepRepr_ShapeRepresentationRelationship>::DownCast(e);
               !rel.IsNull()) {
      if (!rel->IsKind(STANDARD_TYPE(StepRepr_ShapeRepresentationRelationshipWithTransformation))) {
        related[id(rel->Rep1())].push_back(rel->Rep2());
        related[id(rel->Rep2())].push_back(rel->Rep1());
      }
    } else {
      check(!e->IsKind(STANDARD_TYPE(StepShape_NonManifoldSurfaceShapeRepresentation)),
            "stateful non-manifold STEP transfer");
    }
  }
  check(children.size() >= size_t(readers), "not a partitionable STEP assembly");
  // Follow definition representations *and* ordinary representation links.
  // If products share actual topology, defer to the original serial transfer.
  // Shared coordinate systems, units and generic points are not topology.
  std::vector<int> seen(size_t(model->NbEntities()) + 1);
  std::map<int, Entity> targets;
  std::vector<std::pair<int64_t, int>> costs;
  for (auto &[label, stack] : reps) {
    int64_t cost = 0;
    std::vector<Entity> geometry;
    while (!stack.empty()) {
      const auto e = stack.back();
      stack.pop_back();
      check(!e.IsNull(), "missing STEP geometry");
      int index = model->Number(e);
      check(index > 0 && size_t(index) < seen.size(), "unknown STEP entity");
      if (seen[index] == label)
        continue;
      const bool topology = e->IsKind(STANDARD_TYPE(StepShape_TopologicalRepresentationItem)) ||
                            e->IsKind(STANDARD_TYPE(StepShape_ManifoldSolidBrep));
      if (seen[index]) {
        check(!topology && !e->IsKind(STANDARD_TYPE(StepRepr_Representation)),
              "shared STEP topology");
        continue;
      }
      seen[index] = label;
      check(!e->IsKind(STANDARD_TYPE(StepRepr_MappedItem)), "mapped shape dependency");
      // Freeform surface conversion is more expensive than analytic faces.
      // Weights only schedule work; they never affect identity or precision.
      if (topology)
        cost += 2;
      if (const auto s = occ::handle<StepGeom_BSplineSurface>::DownCast(e); !s.IsNull()) {
        check(!s->ControlPointsList().IsNull(), "missing STEP control net");
        cost += 4LL * s->NbControlPointsListI() * s->NbControlPointsListJ();
      } else if (const auto c = occ::handle<StepGeom_BSplineCurve>::DownCast(e); !c.IsNull()) {
        check(!c->ControlPointsList().IsNull(), "missing STEP control polygon");
        cost += c->NbControlPointsList();
      }
      if (e->IsKind(STANDARD_TYPE(StepRepr_Representation))) {
        if (e->IsKind(STANDARD_TYPE(StepShape_AdvancedBrepShapeRepresentation)) ||
            e->IsKind(STANDARD_TYPE(StepShape_ManifoldSurfaceShapeRepresentation)))
          geometry.push_back(e);
        const auto links = related.find(id(e));
        if (links != related.end())
          stack.insert(stack.end(), links->second.begin(), links->second.end());
      }
      auto deps = graph.Shareds(e);
      for (deps.Start(); deps.More(); deps.Next())
        stack.push_back(deps.Value());
    }
    if (!cost || !children.count(label) || roots.count(label))
      continue;
    // Hybrid assemblies may have hundreds of their own B-Reps in addition
    // to their usages. Bind the representation, NEVER the parent product:
    // the latter would suppress its entire descendant tree.
    if (!parents.count(label))
      targets[label] = products.at(label);
    else if (geometry.size() == 1)
      targets[label] = geometry.front();
    else
      continue;
    // Charge per-product setup. Large representations amortize some of
    // their topology cost. Use integer scores so every reader agrees.
    cost += 256;
    constexpr int64_t large = 128 * 1024;
    if (cost > large)
      cost -= (cost - large) / 3;
    costs.emplace_back(-cost, label);
  }
  check(costs.size() >= size_t(readers), "too few independent leaf products");
  std::sort(costs.begin(), costs.end());
  session.batches.resize(readers);
  std::vector<size_t> load(readers, 0);
  for (const auto &[cost, label] : costs) {
    auto slot = std::min_element(load.begin(), load.end());
    session.batches[slot - load.begin()].push_back(targets.at(label));
    *slot += size_t(-cost);
  }
}
// Only the full primary model can authorize target identities. The subset
// worker merely resolves the exact, ordered transfer list in its own session.
static void applyPlan(StepSession &session, int rank, int readers, const Data &plan) {
  using Entity = occ::handle<Standard_Transient>;
  auto model = session.reader.StepModel();
  check(plan.at(2) == model->NbEntities(), "STEP index/entity mismatch");
  std::map<int, Entity> allowed;
  if (!rank) {
    partitionProducts(session, readers);
    const auto &primary = session.batches.front();
    check(plan.at(3) == primary.size(), "primary STEP partition size");
    for (size_t i = 0; i < primary.size(); ++i)
      check(plan.at(4 + i) == model->IdentLabel(primary[i]), "primary STEP partition mismatch");
    for (const auto &batch : session.batches)
      for (const auto &target : batch)
        check(allowed.emplace(model->IdentLabel(target), target).second, "ambiguous STEP target");
  } else {
    for (int i = 1; i <= model->NbEntities(); ++i) {
      auto entity = model->Value(i);
      check(!entity.IsNull(), "missing subset entity");
      if (entity->IsKind(STANDARD_TYPE(StepBasic_ProductDefinition)) ||
          entity->IsKind(STANDARD_TYPE(StepShape_AdvancedBrepShapeRepresentation)) ||
          entity->IsKind(STANDARD_TYPE(StepShape_ManifoldSurfaceShapeRepresentation)))
        check(allowed.emplace(model->IdentLabel(entity), entity).second, "ambiguous subset label");
    }
  }
  session.batches.clear();
  session.batches.resize(readers);
  size_t pos = 3;
  for (int slot = 0; slot < readers; ++slot) {
    if (rank && slot != rank) continue;
    const auto count = plan.at(pos++);
    check(count > 0 && count <= 65536 && count == std::floor(count) && pos + count <= plan.size(),
          "invalid STEP batch size");
    for (int i = 0; i < int(count); ++i) {
      const auto label = plan.at(pos++);
      check(label >= 1 && label <= 2147483647 && label == std::floor(label), "invalid STEP label");
      auto entry = allowed.find(int(label));
      check(entry != allowed.end(), "unknown or repeated STEP target");
      session.batches[slot].push_back(entry->second);
      allowed.erase(entry);
    }
  }
  check(pos == plan.size() && (rank || allowed.empty()), "incomplete STEP plan");
}
Data stepPartition(Shape &result, const char *path, int rank, int readers, const Data *plan) {
  using Clock = std::chrono::steady_clock;
  using Ms = std::chrono::duration<double, std::milli>;
  auto session = std::make_shared<StepSession>();
  auto &reader = session->reader;
  auto start = Clock::now();
  check(reader.ReadFile(path) == IFSelect_RetDone, "STEP read failed");
  session->started = Clock::now();
  if (plan && plan->size() > 3)
    applyPlan(*session, rank, readers, *plan);
  else
    partitionProducts(*session, readers);
  Data data{Ms(session->started - start).count(), Ms(Clock::now() - session->started).count()};
  auto model = reader.StepModel();
  const auto rootTransform = model->InternalParameters.ReadRootTransformation;
  model->InternalParameters.ReadRootTransformation = false;
  BRep_Builder builder;
  TopoDS_Compound compound;
  builder.MakeCompound(compound);
  // Use the high-level reader (including default shape processing and
  // unit initialization), but initialize transfer just once per batch.
  using List = NCollection_HSequence<occ::handle<Standard_Transient>>;
  occ::handle<List> list = new List;
  const auto &batch = session->batches.at(rank);
  for (const auto &pd : batch)
    list->Append(pd);
  const auto transferStart = Clock::now();
  check(reader.TransferList(list) == list->Length(), "partial STEP partition");
  if (plan) {
    data.push_back(model->NbEntities());
    data.push_back(Ms(Clock::now() - transferStart).count());
  }
  for (const auto &pd : batch) {
    auto shape = TransferBRep::ShapeResult(reader.WS()->MapReader(), pd);
    check(!shape.IsNull(), "empty product transfer");
    builder.Add(compound, shape);
    data.push_back(model->IdentLabel(pd));
  }
  model->InternalParameters.ReadRootTransformation = rootTransform;
  result.body = compound;
  if (rank == 0)
    result.step = session;
  return data;
}
Data stepJoin(Shape &result, const Shape *const *inputs, size_t n, const Data &args) {
  using Clock = std::chrono::steady_clock;
  using Ms = std::chrono::duration<double, std::milli>;
  const auto &session = inputs[0]->step;
  check(session && !session->joined && n == session->batches.size(), "invalid STEP reader session");
  session->joined = true;
  auto &reader = session->reader;
  const auto model = reader.StepModel();
  auto tp = reader.WS()->MapReader();
  size_t offset = 0;
  for (size_t rank = 1; rank < n; ++rank) {
    const auto &batch = session->batches[rank];
    const auto &body = inputs[rank]->body;
    check(args.at(offset++) == double(batch.size()) && body.ShapeType() == TopAbs_COMPOUND &&
              size_t(body.NbChildren()) == batch.size(),
          "partition size mismatch");
    TopoDS_Iterator it(body, false, false);
    for (const auto &pd : batch) {
      check(it.More() && args.at(offset++) == model->IdentLabel(pd) && tp->Find(pd).IsNull(),
            "partition product mismatch");
      tp->Bind(pd, new TransferBRep_ShapeBinder(it.Value()));
      it.Next();
    }
  }
  check(offset == args.size(), "trailing products");
  const int roots = reader.NbRootsForTransfer();
  const int transferred = reader.TransferRoots();
  check(roots > 0 && transferred == roots && reader.NbShapes() == roots, "partial STEP join");
  result.body = reader.OneShape();
  check(!result.body.IsNull() && reader.WS()->MapReader() == tp, "lost STEP transfer session");
  auto converted = Clock::now();
  auto catalog = std::make_shared<Catalog>();
  products(reader, *catalog);
  Data path;
  catalog->collect(result.body, path);
  // Verify that OCCT actually consumed the transferred bodies. Comparing
  // extents or names would not establish identity (e.g. mirrored copies).
  std::set<const TopoDS_TShape *> used;
  for (const auto &e : catalog->entries)
    used.insert(e.body.TShape().get());
  for (size_t rank = 0; rank < n; ++rank) {
    Catalog expected;
    expected.collect(inputs[rank]->body, path);
    for (const auto &e : expected.entries)
      check(used.count(e.body.TShape().get()) != 0, "unused STEP partition body");
  }
  catalog->names.clear();
  result.catalog = catalog;
  return {double(catalog->entries.size()),
          double(roots),
          double(transferred),
          0.,
          Ms(converted - session->started).count(),
          Ms(Clock::now() - converted).count(),
          double(catalog->definitions.size())};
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
