// For display retries only. On non-uniform surfaces a good 3D chord may be
// a poor linear segment in UV. Refine the discrete edge before face meshing,
// never the B-Rep. Every incident pcurve must accept the same new 3D point.
#include <BRepMesh_Context.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <IMeshData_Model.hxx>
#include <IMeshData_Curve.hxx>
#include <IMeshData_Edge.hxx>
#include <IMeshData_Face.hxx>
#include <IMeshData_PCurve.hxx>
#include <Geom2d_Curve.hxx>
#include <array>

namespace {
class RecoveryContext final : public BRepMesh_Context {
  size_t room = 32768;
  struct Sample {
    double parameter;
    gp_Pnt2d uv;
  };

  // The 3D and face curves need not have identical parametrizations. Locate
  // a candidate only inside the corresponding existing pcurve interval. The
  // projection is a search aid, never evidence of 3D agreement on its own.
  static bool locate(const IMeshData::IPCurveHandle &pc, const Geom2d_Curve &curve, int j,
                     double fraction, const gp_Pnt &xyz, const gp_Vec &direction, double tolerance,
                     Sample &sample) {
    const auto &surface = pc->GetFace()->GetSurface();
    double l = pc->GetParameter(j - 1), r = pc->GetParameter(j);
    if (!(r > l + Precision::PConfusion()))
      return false;
    auto at = [&](double v) {
      const auto p = curve.Value(v);
      return surface->Value(p.X(), p.Y());
    };
    auto side = [&](double v) { return direction.Dot(gp_Vec(xyz, at(v))); };
    double t = l + (r - l) * fraction;
    if (at(t).Distance(xyz) > tolerance) {
      if (!(side(l) < 0 && side(r) > 0))
        return false;
      for (int k = 0; k < 32; ++k) {
        t = (l + r) * .5;
        if (side(t) > 0)
          r = t;
        else
          l = t;
      }
    }
    if (!(t > pc->GetParameter(j - 1) && t < pc->GetParameter(j)))
      return false;
    sample = {t, curve.Value(t)};
    return surface->Value(sample.uv.X(), sample.uv.Y()).Distance(xyz) <= tolerance;
  }

  static bool needsSplit(const IMeshData::IEdgeHandle &e, int j, double tolerance) {
    const auto &line = e->GetCurve();
    for (int i = 0; i < e->PCurvesNb(); ++i) {
      const auto &pc = e->GetPCurve(i);
      const auto &s = pc->GetFace()->GetSurface();
      if (s->GetType() < GeomAbs_BezierSurface)
        continue;
      for (double f : {.5, .25, .75}) {
        const gp_Pnt2d uv(pc->GetPoint(j - 1).XY() * (1 - f) + pc->GetPoint(j).XY() * f);
        const gp_Pnt xyz(line->GetPoint(j - 1).XYZ() * (1 - f) + line->GetPoint(j).XYZ() * f);
        if (s->Value(uv.X(), uv.Y()).SquareDistance(xyz) > tolerance * tolerance)
          return true;
      }
    }
    return false;
  }

  void refine(const IMeshData::IEdgeHandle &e) {
    if (e.IsNull())
      return;
    const int sides = e->PCurvesNb();
    const auto &line = e->GetCurve();
    if (sides < 1 || sides > 2 || line.IsNull() || e->GetDegenerated() ||
        line->ParametersNb() < 2 || line->ParametersNb() > 4096)
      return;
    const auto &edge = e->GetEdge();
    std::array<occ::handle<Geom2d_Curve>, 2> curves;
    bool complex = false;
    for (int i = 0; i < sides; ++i) {
      const auto &pc = e->GetPCurve(i);
      if (pc.IsNull() || pc->IsInternal() || !pc->GetFace() ||
          pc->ParametersNb() != line->ParametersNb())
        return;
      const auto &face = pc->GetFace()->GetFace();
      const auto &surface = pc->GetFace()->GetSurface();
      if (surface.IsNull() || BRep_Tool::IsClosed(edge, face))
        return;
      complex |= surface->GetType() >= GeomAbs_BezierSurface;
      double a, b;
      curves[i] = BRep_Tool::CurveOnSurface(edge, face, a, b);
      if (curves[i].IsNull())
        return;
    }
    if (!complex || !BRep_Tool::IsGeometric(edge))
      return;
    const BRepAdaptor_Curve curve(edge);
    const auto &params = GetParameters();
    const double tol = std::min(params.Deflection, .008);
    const double err = std::min(tol, BRep_Tool::Tolerance(edge));
    int remaining = 256;
    for (int depth = 0; depth < 6 && remaining && room; ++depth) {
      bool changed = false;
      for (int j = line->ParametersNb() - 1; j > 0 && remaining && room; --j) {
        const double a = line->GetParameter(j - 1), b = line->GetParameter(j);
        if (!(b > a + Precision::PConfusion()) || !needsSplit(e, j, tol))
          continue;
        const gp_Vec direction(line->GetPoint(j - 1), line->GetPoint(j));
        for (const double f : {.5, .375, .625}) {
          const double t = a + (b - a) * f;
          const auto xyz = curve.Value(t);
          if (std::min(xyz.Distance(line->GetPoint(j - 1)), xyz.Distance(line->GetPoint(j))) <
              params.MinSize)
            continue;
          std::array<Sample, 2> samples;
          bool valid = true;
          for (int i = 0; i < sides && valid; ++i)
            valid = locate(e->GetPCurve(i), *curves[i], j, f, xyz, direction, err, samples[i]);
          if (!valid)
            continue;
          // Any insertion exception discards the entire pass, not just one side.
          line->InsertPoint(j, xyz, t);
          for (int i = 0; i < sides; ++i)
            e->GetPCurve(i)->InsertPoint(j, samples[i].uv, samples[i].parameter);
          --remaining;
          --room;
          changed = true;
          break;
        }
      }
      if (!changed)
        break;
    }
  }

public:
  explicit RecoveryContext(IMeshTools_MeshAlgoType kind) : BRepMesh_Context(kind) {}
  bool DiscretizeEdges() override {
    if (!BRepMesh_Context::DiscretizeEdges())
      return false;
    const auto &model = GetModel();
    if (model.IsNull())
      return false;
    for (int i = 0; room && i < model->EdgesNb(); ++i)
      refine(model->GetEdge(i));
    return true;
  }
  size_t inserted() const { return 32768 - room; }
};
}
