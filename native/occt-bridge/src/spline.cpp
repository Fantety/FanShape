#include "internal.hxx"
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepLib.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRep_Builder.hxx>
#include <GeomLProp_SLProps.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <ShapeAnalysis_FreeBounds.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>

namespace {
// Wire format: one (interval count, periodic flag) per axis followed by
// triples, with u varying fastest. Validate sizes before allocating arrays.
struct Axis {
  int n, poles;
  bool periodic;
  NCollection_Array1<double> knots;
  NCollection_Array1<int> mult;
  static int intervals(double x) {
    check(x >= 4 && x <= 4096 && std::floor(x) == x, "invalid spline size");
    return int(x);
  }
  Axis(const Data &a, size_t i)
      : n(intervals(a.at(i))), periodic(a.at(i + 1) == 1), knots(1, n + 1),
        mult(1, n + 1) {
    check(periodic || a.at(i + 1) == 0, "invalid periodic flag");
    poles = periodic ? n : n + 3;
    for (int j = 1; j <= n + 1; ++j) {
      knots(j) = double(j - 1) / n;
      mult(j) = !periodic && (j == 1 || j == n + 1) ? 4 : 1;
    }
  }
};
gp_Pnt readPoint(const Data &a, size_t &i) {
  gp_Pnt p(a.at(i), a.at(i + 1), a.at(i + 2));
  i += 3;
  return p;
}
} // namespace

TopoDS_Edge splineEdge(const Data &a, size_t &i, const gp_Pnt &start,
                       const Policy &p) {
  Axis u(a, i);
  i += 2;
  NCollection_Array1<gp_Pnt> poles(1, u.poles);
  for (int j = 1; j <= u.poles; ++j)
    poles(j) = readPoint(a, i);
  occ::handle<Geom_BSplineCurve> curve =
      new Geom_BSplineCurve(poles, u.knots, u.mult, 3, u.periodic);
  check(curve->StartPoint().Distance(start) <= p.length, Status::Feature,
        "spline start mismatch");
  BRepBuilderAPI_MakeEdge edge(curve);
  check(edge.IsDone(), Status::Feature, "invalid spline edge");
  return edge.Edge();
}

TopoDS_Face splineProfile(const Data &a, const Policy &p) {
  size_t i = 0;
  const auto start = readPoint(a, i);
  check(a.at(i++) == 3, "expected a spline");
  auto edge = splineEdge(a, i, start, p);
  check(i == a.size(), "trailing spline data");
  BRepBuilderAPI_MakeWire wire(edge);
  double first, last;
  const auto curve = BRep_Tool::Curve(edge, first, last);
  const auto end = curve->Value(last);
  if (end.Distance(start) > p.fuzzy)
    wire.Add(BRepBuilderAPI_MakeEdge(end, start).Edge());
  check(wire.IsDone() && BRep_Tool::IsClosed(wire.Wire()), Status::Feature,
        "function profile failed to close");
  BRepBuilderAPI_MakeFace face(wire.Wire(), true);
  check(face.IsDone() && BRepCheck_Analyzer(face.Face()).IsValid(),
        Status::Feature, "invalid function profile; check planarity and self-intersection");
  return face.Face();
}

TopoDS_Shape functionSurface(const Data &a, const Policy &p) {
  const bool cap = a.at(0) == 1;
  const double thickness = a.at(1);
  Axis u(a, 2), v(a, 4);
  check((!cap || !thickness) && u.n <= 512 && v.n <= 512 &&
            u.n * v.n <= 65536 && a.size() == 6 + size_t(3 * u.poles * v.poles),
        "invalid surface data");
  size_t cursor = 6;
  NCollection_Array2<gp_Pnt> poles(1, u.poles, 1, v.poles);
  for (int j = 1; j <= v.poles; ++j)
    for (int i = 1; i <= u.poles; ++i)
      poles(i, j) = readPoint(a, cursor);
  occ::handle<Geom_BSplineSurface> surface = new Geom_BSplineSurface(
      poles, u.knots, v.knots, u.mult, v.mult, 3, 3, u.periodic, v.periodic);
  BRepBuilderAPI_MakeFace maker(surface, p.fuzzy);
  check(maker.IsDone(), Status::Feature, "cannot build spline surface");
  auto face = maker.Face();
  if (thickness) {
    GeomLProp_SLProps props(surface, 2, p.fuzzy);
    for (int i = 0; i <= 2 * u.n; ++i) {
      for (int j = 0; j <= 2 * v.n; ++j) {
        props.SetParameters(double(i) / (2 * u.n), double(j) / (2 * v.n));
        check(props.IsCurvatureDefined() &&
                  thickness * props.MaxCurvature() < 1 - p.direction &&
                  thickness * props.MinCurvature() < 1 - p.direction,
              Status::Feature, "surface offset folds or has singular normal");
      }
    }
    BRepOffsetAPI_MakeThickSolid thick;
    thick.MakeThickSolidBySimple(face, thickness);
    check(thick.IsDone() && thick.Shape().ShapeType() == TopAbs_SOLID,
          Status::Feature, "normal offset failed to form a solid");
    auto solid = TopoDS::Solid(thick.Shape());
    check(BRepLib::OrientClosedSolid(solid), Status::Topology, "open offset shell");
    return solid;
  }
  BRep_Builder builder;
  TopoDS_Shell shell;
  builder.MakeShell(shell);
  builder.Add(shell, face);
  if (!BRep_Tool::IsClosed(shell)) {
    check(cap, Status::Feature, "open surface requires cap=true or thickness");
    ShapeAnalysis_FreeBounds bounds(shell, false, true);
    check(!TopExp_Explorer(bounds.GetOpenWires(), TopAbs_EDGE).More(),
          Status::Feature, "incomplete cap boundary");
    BRepBuilderAPI_Sewing sew(p.fuzzy);
    sew.Add(face);
    for (TopExp_Explorer it(bounds.GetClosedWires(), TopAbs_WIRE); it.More(); it.Next()) {
      BRepBuilderAPI_MakeFace end(TopoDS::Wire(it.Current()), true);
      check(end.IsDone(), Status::Feature, "non-planar cap boundary");
      sew.Add(end.Face());
    }
    sew.Perform();
    auto skin = sew.SewedShape();
    check(!skin.IsNull() && skin.ShapeType() == TopAbs_SHELL &&
              !sew.NbFreeEdges() && !sew.NbMultipleEdges(),
          Status::Topology, "cap leaves open or non-manifold edges");
    shell = TopoDS::Shell(skin);
  }
  check(BRep_Tool::IsClosed(shell), Status::Topology, "open surface shell");
  shell.Closed(true);
  auto solid = BRepBuilderAPI_MakeSolid(shell).Solid();
  check(BRepLib::OrientClosedSolid(solid), Status::Topology, "cannot orient surface");
  return solid;
}
