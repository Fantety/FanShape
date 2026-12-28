// Display only: a full periodic analytic band may fail the UV wire test at
// its seam. Reuse BOTH neighbouring boundary polygons exactly (no resampling,
// tolerance changes, hole filling, or sewing). Reject any other trim.
#include <BRepAdaptor_Curve.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRep_Builder.hxx>
#include <Geom2dAdaptor_Curve.hxx>
#include <Poly_PolygonOnTriangulation.hxx>
#include <TopoDS_Vertex.hxx>
#include <array>
#include <cstdint>

namespace {
constexpr double twoPi = 6.28318530717958647692;
struct Ring {
  double v = 0, radius = 0, residual = 0;
  std::vector<gp_Pnt> points;
  std::vector<double> angles;
};

bool boundaryRing(const TopoDS_Edge &edge, const BRepAdaptor_Surface &surface, Ring &ring,
                  size_t limit) {
  occ::handle<Poly_PolygonOnTriangulation> polygon;
  occ::handle<Poly_Triangulation> adjacent;
  TopLoc_Location location;
  BRep_Tool::PolygonOnTriangulation(edge, polygon, adjacent, location);
  if (polygon.IsNull() || adjacent.IsNull() || polygon->NbNodes() < 4 ||
      size_t(polygon->NbNodes() - 1) > limit)
    return false;
  const gp_Pnt a = surface.Value(0, ring.v), b = surface.Value(twoPi / 2, ring.v);
  const gp_Pnt center((a.XYZ() + b.XYZ()) * .5);
  const gp_Vec x(center, a), y(center, surface.Value(twoPi / 4, ring.v));
  ring.radius = x.Magnitude();
  if (!(ring.radius > Precision::Confusion()))
    return false;
  double tolerance = BRep_Tool::Tolerance(edge);
  for (TopExp_Explorer v(edge, TopAbs_VERTEX); v.More(); v.Next())
    tolerance = std::max(tolerance, BRep_Tool::Tolerance(TopoDS::Vertex(v.Current())));
  for (int i = 1; i <= polygon->NbNodes(); ++i) {
    const int node = polygon->Node(i);
    if (node < 1 || node > adjacent->NbNodes())
      return false;
    const auto point = adjacent->Node(node).Transformed(location.Transformation());
    const gp_Vec radial(center, point);
    const double angle = std::atan2(radial.Dot(y), radial.Dot(x));
    const double error = point.Distance(surface.Value(angle, ring.v));
    if (!(error <= tolerance))
      return false;
    ring.residual = std::max(ring.residual, error);
    ring.points.push_back(point);
    ring.angles.push_back(angle);
  }
  if (ring.points.front().SquareDistance(ring.points.back()) != 0.)
    return false;
  if (std::remainder(ring.angles[1] - ring.angles[0], twoPi) < 0) {
    std::reverse(ring.points.begin(), ring.points.end());
    std::reverse(ring.angles.begin(), ring.angles.end());
  }
  for (size_t i = 1; i < ring.angles.size(); ++i) {
    const double step = std::remainder(ring.angles[i] - ring.angles[i - 1], twoPi);
    if (!(step > 0 && step < twoPi / 4))
      return false;
    ring.angles[i] = ring.angles[i - 1] + step;
  }
  return std::abs(ring.angles.back() - ring.angles.front() - twoPi) < 1e-9;
}

// Return the conservative chord deviation, or -1 without modifying the copy.
double meshPeriodicBand(const TopoDS_Face &face, size_t limit, double target) {
  if (face.NbChildren() != 1 || !BRep_Tool::IsGeometric(face))
    return -1;
  BRepAdaptor_Surface surface(face);
  if (surface.GetType() != GeomAbs_Cone && surface.GetType() != GeomAbs_Cylinder)
    return -1;
  TopoDS_Edge seam;
  std::array<Ring, 2> rings;
  unsigned circles = 0, seams = 0;
  for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
    const auto &edge = TopoDS::Edge(it.Current());
    if (BRep_Tool::Degenerated(edge))
      return -1;
    double first, last;
    auto curve = BRep_Tool::CurveOnSurface(edge, face, first, last);
    if (curve.IsNull() || Geom2dAdaptor_Curve(curve, first, last).GetType() != GeomAbs_Line)
      return -1;
    const auto a = curve->Value(first), b = curve->Value(last);
    if (BRep_Tool::IsClosed(edge, face)) {
      if (++seams > 2 || (seams == 2 && !edge.IsSame(seam)) || std::abs(a.X() - b.X()) > 1e-9)
        return -1;
      seam = edge;
    } else {
      if (circles == 2 || std::abs(a.Y() - b.Y()) > Precision::Confusion() ||
          std::abs(std::abs(a.X() - b.X()) - twoPi) > Precision::Confusion() ||
          BRepAdaptor_Curve(edge).GetType() != GeomAbs_Circle)
        return -1;
      Ring &ring = rings[circles++];
      ring.v = (a.Y() + b.Y()) * .5;
      if (!boundaryRing(edge, surface, ring, limit))
        return -1;
    }
  }
  if (seams != 2 || circles != 2 || !BRepCheck_Analyzer(face).IsValid())
    return -1;
  auto &[low, high] = rings;
  if (low.v > high.v)
    std::swap(low, high);
  if (high.v - low.v <= Precision::Confusion())
    return -1;
  const double shift = twoPi * std::round((low.angles.front() - high.angles.front()) / twoPi);
  for (double &u : high.angles)
    u += shift;
  const auto n = low.points.size(), m = high.points.size();
  if (n + m - 2 > limit || n + m > size_t(INT32_MAX))
    return -1;
  occ::handle<Poly_Triangulation> tri = new Poly_Triangulation(int(n + m), int(n + m - 2), true);
  const auto inverse = face.Location().Transformation().Inverted();
  int node = 0;
  for (const auto &ring : rings)
    for (size_t i = 0; i < ring.points.size(); ++i) {
      tri->SetNode(++node, ring.points[i].Transformed(inverse));
      tri->SetUVNode(node, gp_Pnt2d(ring.angles[i], ring.v));
    }
  size_t i = 0, j = 0;
  double maxSpan = 0;
  while (i + 1 < n || j + 1 < m) {
    const bool advanceLow = j + 1 == m || (i + 1 < n && low.angles[i + 1] <= high.angles[j + 1]);
    const double next = advanceLow ? low.angles[i + 1] : high.angles[j + 1];
    const auto bounds = std::minmax({low.angles[i], high.angles[j], next});
    maxSpan = std::max(maxSpan, bounds.second - bounds.first);
    int a = int(i + 1), b = int(n + j + 1);
    tri->SetTriangle(int(i + j + 1), Poly_Triangle(a, advanceLow ? a + 1 : b + 1, b));
    if (advanceLow)
      ++i;
    else
      ++j;
  }
  // On a cone or cylinder the radius varies linearly in V. For every
  // triangle the circular-section chord deficit is bounded by this sagitta.
  const double error = std::max(low.residual, high.residual) +
                       std::max(low.radius, high.radius) * (1 - std::cos(maxSpan * .5));
  if (maxSpan >= twoPi / 4 || !(error <= target))
    return -1;
  tri->Deflection(error);
  BRep_Builder().UpdateFace(face, tri);
  return error;
}
}
