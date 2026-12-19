#include "internal.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepGProp.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <GProp_GProps.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <Geom2d_Curve.hxx>
#include <Standard_Failure.hxx>
#include <TopoDS_Wire.hxx>

namespace {
struct Use {
  TopoDS_Face face;
  TopoDS_Edge edge;
};

// The tangent follows the oriented boundary of the first face. Do not infer
// a sign from the UV handedness or from a seam's two occurrences.
bool normalAt(const Use &use, double t, const gp_Pnt &p, const Policy &tol,
              gp_Vec &n) {
  double lo, hi;
  auto pc = BRep_Tool::CurveOnSurface(use.edge, use.face, lo, hi);
  if (pc.IsNull() || t < lo || t > hi)
    return false;
  auto uv = pc->Value(t);
  gp_Pnt onFace;
  gp_Vec du, dv;
  BRepAdaptor_Surface(use.face, false).D1(uv.X(), uv.Y(), onFace, du, dv);
  if (onFace.Distance(p) > tol.length)
    return false;
  n = du.Crossed(dv);
  if (!std::isfinite(n.Magnitude()) || n.Magnitude() < tol.fuzzy)
    return false;
  n.Normalize();
  if (use.face.Orientation() == TopAbs_REVERSED)
    n.Reverse();
  return true;
}

int relation(const std::vector<Use> &uses, const BRepAdaptor_Curve &curve,
             const Policy &tol) {
  if (uses.size() != 2 || uses[0].face.IsSame(uses[1].face) ||
      !BRep_Tool::SameParameter(uses[0].edge) ||
      uses[0].edge.Orientation() == uses[1].edge.Orientation())
    return 0;
  try {
    int result = 0;
    for (double fraction : {0.25, 0.5, 0.75}) {
      double t = curve.FirstParameter() +
                 fraction * (curve.LastParameter() - curve.FirstParameter());
      gp_Pnt p;
      gp_Vec tangent, a, b;
      curve.D1(t, p, tangent);
      if (!std::isfinite(tangent.Magnitude()) || tangent.Magnitude() < tol.fuzzy ||
          !normalAt(uses[0], t, p, tol, a) ||
          !normalAt(uses[1], t, p, tol, b))
        return 0;
      tangent.Normalize();
      if (uses[0].edge.Orientation() == TopAbs_REVERSED)
        tangent.Reverse();
      if (std::abs(tangent.Dot(a)) > tol.direction ||
          std::abs(tangent.Dot(b)) > tol.direction)
        return 0;
      const double sine = tangent.Dot(a.Crossed(b));
      int kind = std::abs(sine) <= tol.direction ? (a.Dot(b) > 0 ? 3 : 0)
                                                : (sine > 0 ? 1 : 2);
      if (!kind || (result && result != kind))
        return 0;
      result = kind;
    }
    return result;
  } catch (const Standard_Failure &) {
    return 0; // Singular derivatives do not invalidate incidence data.
  }
}
} // namespace

// V2 topology layout: counts, per-face analytic extensions + ordered wires,
// then fixed-width edge records. Indices match faceInfo and edges, including
// holes in the latter's numbering for seam and degenerate edges.
// Sparse extension keyed by the exact same edge map as edges and topology.
// Keep their V2 records unchanged, including for callers of the original ops.
Data ellipseInfo(const TopoDS_Shape &solid, const Policy &tol) {
  Data out;
  const auto edges = indexOf(solid, TopAbs_EDGE);
  for (int i = 1; i <= edges.Extent(); ++i) {
    const auto edge = TopoDS::Edge(edges(i));
    if (BRep_Tool::Degenerated(edge))
      continue;
    const BRepAdaptor_Curve curve(edge);
    if (curve.GetType() != GeomAbs_Ellipse)
      continue;
    const auto e = curve.Ellipse();
    const auto center = e.Location();
    const auto axis = e.Axis().Direction();
    const auto u = e.XAxis().Direction();
    out.insert(out.end(), {double(i), center.X(), center.Y(), center.Z(),
                           axis.X(), axis.Y(), axis.Z(), u.X(), u.Y(), u.Z(),
                           e.MajorRadius(), e.MinorRadius(), curve.FirstParameter(),
                           curve.LastParameter(), GCPnts_AbscissaPoint::Length(curve, tol.integration)});
  }
  return out;
}

Data topology(const TopoDS_Shape &solid, const Policy &tol) {
  auto faces = indexOf(solid, TopAbs_FACE);
  auto edges = indexOf(solid, TopAbs_EDGE);
  std::vector<std::vector<Use>> uses(edges.Extent() + 1);
  Data out{double(faces.Extent()), double(edges.Extent())};
  for (int i = 1; i <= faces.Extent(); ++i) {
    auto face = TopoDS::Face(faces(i));
    BRepAdaptor_Surface surface(face);
    gp_Pnt origin;
    double side = 0, low = 0, high = 0;
    switch (surface.GetType()) {
    case GeomAbs_Cylinder: {
      const auto cylinder = surface.Cylinder();
      origin = cylinder.Location();
      side = (cylinder.Direct() != (face.Orientation() == TopAbs_REVERSED)) ? 1 : -1;
      low = surface.FirstVParameter();
      high = surface.LastVParameter();
      break;
    }
    case GeomAbs_Cone:
      origin = surface.Cone().Location();
      break;
    case GeomAbs_Torus:
      origin = surface.Torus().Location();
      break;
    default:
      break;
    }
    out.insert(out.end(), {origin.X(), origin.Y(), origin.Z(), side, low, high});
    auto outer = BRepTools::OuterWire(face);
    for (TopExp_Explorer it(face, TopAbs_WIRE); it.More(); it.Next()) {
      auto wire = TopoDS::Wire(it.Current());
      out.push_back(wire.IsSame(outer) ? 1. : 0.);
      const auto count = out.size();
      out.push_back(0);
      for (BRepTools_WireExplorer walk(wire, face); walk.More(); walk.Next()) {
        const auto &edge = walk.Current();
        int index = edges.FindIndex(edge);
        check(index > 0, Status::Topology, "wire edge not in shape");
        uses[index].push_back({face, edge});
        out.push_back(edge.Orientation() == TopAbs_REVERSED ? -index : index);
      }
      out[count] = double(out.size() - count - 1);
      check(out[count] == wire.NbChildren(), Status::Topology, "incomplete wire traversal");
    }
  }
  for (int i = 1; i <= edges.Extent(); ++i) {
    const auto edge = TopoDS::Edge(edges(i));
    bool seam = false;
    for (const auto &u : uses[i])
      seam |= BRep_Tool::IsClosed(u.edge, u.face);
    int type = 0, joint = 0;
    double length = 0, radius = 0;
    gp_Pnt start, end, center;
    gp_Vec axis(0, 0, 0);
    if (BRep_Tool::Degenerated(edge)) {
      type = 5;
      start = end = BRep_Tool::Pnt(TopExp::FirstVertex(edge));
    } else {
      BRepAdaptor_Curve curve(edge);
      start = curve.Value(curve.FirstParameter());
      end = curve.Value(curve.LastParameter());
      GProp_GProps mass;
      BRepGProp::LinearProperties(edge, mass);
      length = mass.Mass();
      switch (curve.GetType()) {
      case GeomAbs_Line:
        type = 1;
        axis = curve.Line().Direction();
        break;
      case GeomAbs_Circle:
        type = 2;
        axis = curve.Circle().Axis().Direction();
        radius = curve.Circle().Radius();
        center = curve.Circle().Location();
        break;
      case GeomAbs_Ellipse:
        type = 3;
        center = curve.Ellipse().Location();
        axis = curve.Ellipse().Axis().Direction();
        break;
      case GeomAbs_BSplineCurve:
      case GeomAbs_BezierCurve:
        type = 4;
        break;
      default:
        break;
      }
      if (!seam)
        joint = relation(uses[i], curve, tol);
    }
    out.insert(out.end(), {double(type), length, start.X(), start.Y(), start.Z(),
                           end.X(), end.Y(), end.Z(), center.X(), center.Y(),
                           center.Z(), axis.X(), axis.Y(), axis.Z(), radius,
                           double(seam), double(joint)});
  }
  return out;
}
