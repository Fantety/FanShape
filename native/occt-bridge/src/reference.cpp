#include "internal.hxx"
#include <BRepBndLib.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <Bnd_Box.hxx>
#include <STEPControl_Reader.hxx>
#include <Standard_Failure.hxx>
#include <StepBasic_Product.hxx>
#include <StepBasic_ProductDefinition.hxx>
#include <StepBasic_ProductDefinitionFormation.hxx>
#include <StepData_StepModel.hxx>
#include <TopoDS_Iterator.hxx>
#include <TransferBRep.hxx>
#include <Transfer_TransientProcess.hxx>
#include <XSControl_TransferReader.hxx>
#include <XSControl_WorkSession.hxx>
#include <unordered_map>

// Keep the occurrence tree separate from the strict, deduplicated solid map.
// Iterator accumulates parent locations. Never descend into a solid's shells.
struct Catalog {
  struct Entry {
    TopoDS_Shape body;
    Data path;
    std::string name;
  };
  std::vector<Entry> entries;
  std::unordered_map<const TopoDS_TShape *, std::string> names;
  size_t visited = 0;

  void collect(const TopoDS_Shape &s, Data &path) {
    check(++visited <= 16384 && path.size() <= 32,
          "reference hierarchy exceeds 16384 nodes or 32 levels");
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
    check(entries.size() < 4096, "reference exceeds 4096 occurrences");
    auto name = names.find(s.TShape().get());
    entries.push_back({s, path, name == names.end() ? "" : name->second});
  }
};

// Only look up products in the model already transferred by STEPControl.
// Do not resolve references to other files or guess names from entity order.
static void products(STEPControl_Reader &reader, Catalog &catalog) {
  const auto model = reader.StepModel();
  const auto transfer = reader.WS()->TransferReader()->TransientProcess();
  for (int i = 1; i <= model->NbEntities() && catalog.names.size() < 16384; ++i) {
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

Data readReference(Shape &result, const char *path, bool step) {
  auto catalog = std::make_shared<Catalog>();
  int roots = 1, transferred = 1;
  if (step) {
    STEPControl_Reader reader;
    check(reader.ReadFile(path) == IFSelect_RetDone, "STEP read failed");
    roots = reader.NbRootsForTransfer();
    transferred = reader.TransferRoots();
    check(transferred > 0, "STEP transfer failed");
    result.body = reader.OneShape();
    products(reader, *catalog);
  } else {
    BRep_Builder builder;
    check(BRepTools::Read(result.body, path, builder), "BREP read failed");
  }
  check(!result.body.IsNull(), "empty reference");
  Data indices;
  catalog->collect(result.body, indices);
  catalog->names.clear();
  result.catalog = catalog;
  return {double(catalog->entries.size()), double(roots), double(transferred)};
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

Data referenceMember(const Shape &file, double index, Shape &out) {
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
  if (bounded) {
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
  data.push_back(double(entry.path.size()));
  data.insert(data.end(), entry.path.begin(), entry.path.end());
  for (unsigned char ch : entry.name)
    data.push_back(ch);
  return data;
}
