// A retry hint is an ordering hint only. Use OCCT's own face discretizer on
// the very same model (including every healed edge and neighbouring pcurve).
// A successful hint never substitutes for meshing the rest of the definition.
#include <IMeshData_Model.hxx>
#include <IMeshTools_ModelAlgo.hxx>

namespace {
class FaceRange final : public IMeshData_Model {
  occ::handle<IMeshData_Model> model;
  int selected;
  bool first;

public:
  FaceRange(const occ::handle<IMeshData_Model> &m, int index, bool probe)
      : IMeshData_Model(m->GetShape()), model(m), selected(index),
        first(probe) {}
  double GetMaxSize() const override { return model->GetMaxSize(); }
  int EdgesNb() const override { return model->EdgesNb(); }
  const IMeshData::IEdgeHandle &GetEdge(int i) const override {
    return model->GetEdge(i);
  }
  int FacesNb() const override { return first ? 1 : model->FacesNb() - 1; }
  const IMeshData::IFaceHandle &GetFace(int i) const override {
    return model->GetFace(first ? selected : (i < selected ? i : i + 1));
  }
  const IMeshData::IFaceHandle &AddFace(const TopoDS_Face &) override {
    throw Standard_Failure("read-only discrete face range");
  }
  const IMeshData::IEdgeHandle &AddEdge(const TopoDS_Edge &) override {
    throw Standard_Failure("read-only discrete edge range");
  }
};

class OrderedContext final : public BRepMesh_Context {
  unsigned hint;

public:
  int skipped = 0;
  unsigned missing = 0;
  OrderedContext(IMeshTools_MeshAlgoType type, unsigned previous)
      : BRepMesh_Context(type), hint(previous) {}
  bool DiscretizeFaces(const Message_ProgressRange &range) override {
    const auto &model = GetModel();
    if (model.IsNull() || !hint || hint > unsigned(model->FacesNb()) ||
        model->FacesNb() < 16)
      return BRepMesh_Context::DiscretizeFaces(range);
    const int index = int(hint) - 1;
    const auto &face = model->GetFace(index)->GetFace();
    // A second occurrence of this very TFace might still provide a mesh.
    for (int i = 0; i < model->FacesNb(); ++i)
      if (i != index && model->GetFace(i)->GetFace().IsPartner(face))
        return BRepMesh_Context::DiscretizeFaces(range);
    auto algo = GetFaceDiscret();
    Message_ProgressScope progress(range, nullptr, 2);
    if (!algo->Perform(new FaceRange(model, index, true), GetParameters(),
                       progress.Next()))
      return false;
    TopLoc_Location loc;
    if (range.More() && !model->GetFace(index)->IsSet(IMeshData_UserBreak) &&
        BRep_Tool::Triangulation(face, loc).IsNull()) {
      // Postprocessing only commits edge polygons and estimates deflection;
      // it cannot supply the missing triangulation. No partial mesh escapes.
      missing = hint;
      skipped = model->FacesNb() - 1;
      return true;
    }
    return algo->Perform(new FaceRange(model, index, false), GetParameters(),
                         progress.Next());
  }
  bool PostProcessModel() override {
    if (skipped)
      return true;
    if (!BRepMesh_Context::PostProcessModel())
      return false;
    const auto &model = GetModel();
    if (!model.IsNull()) {
      for (int i = 0; i < model->FacesNb(); ++i) {
        TopLoc_Location loc;
        const auto &face = model->GetFace(i);
        if (!face->IsSet(IMeshData_UserBreak) &&
            BRep_Tool::Triangulation(face->GetFace(), loc).IsNull()) {
          missing = unsigned(i + 1);
          break;
        }
      }
    }
    return true;
  }
};
} // namespace
