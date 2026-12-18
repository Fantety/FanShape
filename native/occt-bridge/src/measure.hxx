#pragma once
#include <BRepAdaptor_Curve2d.hxx>
#include <array>
#include <math.hxx>
#include <math_Vector.hxx>

// Divergence theorem for volume and the three first moments, Green's
// theorem on each trimmed UV domain. Integrate exact D1 evaluations,
// splitting at p-curve knots. Work relative to a nearby point to avoid
// cancellation for translated solids. A seam contributes both p-curves.
struct Mass {
  double volume, area;
  gp_Pnt center;
};
static Mass integrate(const TopoDS_Shape &s, const gp_Pnt &ref, int order) {
  math_Vector nodes(1, order), weights(1, order);
  math::GaussPoints(order, nodes);
  math::GaussWeights(order, weights);
  std::array<double, 5> sum{}, carry{};
  auto accumulate = [&](gp_Pnt p, gp_Vec normal, double w, double area) {
    gp_Vec r(ref, p);
    double flux = w * normal.Dot(r);
    double term[] = {flux / 3., area, flux * r.X() / 4., flux * r.Y() / 4.,
                     flux * r.Z() / 4.};
    for (int m = 0; m < 5; ++m) {
      double value = term[m] - carry[m], next = sum[m] + value;
      carry[m] = (next - sum[m]) - value;
      sum[m] = next;
    }
  };
  for (TopExp_Explorer it(s, TopAbs_FACE); it.More(); it.Next()) {
    auto face = TopoDS::Face(it.Current());
    const double sign = face.Orientation() == TopAbs_REVERSED ? -1. : 1.;
    face.Orientation(TopAbs_FORWARD);
    BRepAdaptor_Surface surface(face);
    double u0 = 0.5 * (surface.FirstUParameter() + surface.LastUParameter());
    for (TopExp_Explorer edges(face, TopAbs_EDGE); edges.More(); edges.Next()) {
      auto edge = TopoDS::Edge(edges.Current());
      if (edge.Orientation() != TopAbs_FORWARD &&
          edge.Orientation() != TopAbs_REVERSED)
        continue;
      BRepAdaptor_Curve2d c(edge, face);
      BRepAdaptor_Curve curve;
      bool correct =
          !BRep_Tool::Degenerated(edge) && BRep_Tool::SameParameter(edge);
      if (correct)
        curve.Initialize(edge);
      int n = c.NbIntervals(GeomAbs_CN);
      NCollection_Array1<double> knots(1, n + 1);
      c.Intervals(knots, GeomAbs_CN);
      for (int k = 1; k <= n; ++k) {
        double dt = (knots(k + 1) - knots(k)) * 0.5;
        for (int i = 1; i <= order; ++i) {
          gp_Pnt2d uv;
          gp_Vec2d tangent;
          c.D1(knots(k) + dt * (nodes(i) + 1.), uv, tangent);
          double du = (uv.X() - u0) * 0.5;
          double dw = weights(i) * dt *
                      (edge.Orientation() == TopAbs_FORWARD ? 1. : -1.);
          // Close the narrow strip between the approximated p-curve and
          // the common 3D edge. Otherwise tiny mismatches dominate thin walls.
          if (correct) {
            gp_Pnt a, b;
            gp_Vec xu, xv, db;
            surface.D1(uv.X(), uv.Y(), a, xu, xv);
            curve.D1(knots(k) + dt * (nodes(i) + 1.), b, db);
            auto normal = gp_Vec(a, b).Crossed(
                (xu * tangent.X() + xv * tangent.Y() + db) * 0.5);
            auto axis = xu.Crossed(xv);
            if (axis.SquareMagnitude() > 1.e-30)
              accumulate(gp_Pnt((a.XYZ() + b.XYZ()) * 0.5), normal, dw * sign,
                         dw * normal.Dot(axis.Normalized()));
          }
          double scale = dw * du * tangent.Y();
          if (scale == 0.)
            continue;
          for (int j = 1; j <= order; ++j) {
            gp_Pnt p;
            gp_Vec xu, xv;
            surface.D1(u0 + du * (1. + nodes(j)), uv.Y(), p, xu, xv);
            auto normal = xu.Crossed(xv);
            double w = weights(j) * scale;
            accumulate(p, normal, w * sign, w * normal.Magnitude());
          }
        }
      }
    }
  }
  check(sum[0] > 0., Status::Measurement, "nonpositive integrated volume");
  return {sum[0], sum[1],
          ref.Translated(gp_Vec(sum[2], sum[3], sum[4]) / sum[0])};
}
