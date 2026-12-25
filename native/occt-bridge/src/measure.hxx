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
    // A straight isoparametric trim may span many non-analytic spline
    // intervals. P-curve knots alone cannot resolve the surface derivatives.
    NCollection_Array1<double> us(1, surface.NbUIntervals(GeomAbs_CN) + 1);
    NCollection_Array1<double> vs(1, surface.NbVIntervals(GeomAbs_CN) + 1);
    surface.UIntervals(us, GeomAbs_CN);
    surface.VIntervals(vs, GeomAbs_CN);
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
      std::set<double> cuts{c.FirstParameter(), c.LastParameter()};
      auto subdivide = [&](auto &adaptor) {
        NCollection_Array1<double> knots(1, adaptor.NbIntervals(GeomAbs_CN) + 1);
        adaptor.Intervals(knots, GeomAbs_CN);
        for (int k = 2; k < knots.Upper(); ++k)
          if (knots(k) > c.FirstParameter() && knots(k) < c.LastParameter())
            cuts.insert(knots(k));
      };
      subdivide(c);
      if (correct)
        subdivide(curve);
      if (c.GetType() == GeomAbs_Line) {
        const auto a = c.Value(c.FirstParameter()), b = c.Value(c.LastParameter());
        auto split = [&](const auto &ticks, double x, double y) {
          if (x == y) return;
          for (int k = 2; k < ticks.Upper(); ++k) {
            double t = (ticks(k) - x) / (y - x);
            if (t > 0 && t < 1)
              cuts.insert(c.FirstParameter() + (c.LastParameter() - c.FirstParameter()) * t);
          }
        };
        split(vs, a.Y(), b.Y());
        split(us, a.X(), b.X());
      }
      for (auto k = cuts.begin(); std::next(k) != cuts.end(); ++k) {
        double dt = (*std::next(k) - *k) * 0.5;
        for (int i = 1; i <= order; ++i) {
          gp_Pnt2d uv;
          gp_Vec2d tangent;
          c.D1(*k + dt * (nodes(i) + 1.), uv, tangent);
          double dw = weights(i) * dt *
                      (edge.Orientation() == TopAbs_FORWARD ? 1. : -1.);
          // Close the narrow strip between the approximated p-curve and
          // the common 3D edge. Otherwise tiny mismatches dominate thin walls.
          if (correct) {
            gp_Pnt a, b;
            gp_Vec xu, xv, db;
            surface.D1(uv.X(), uv.Y(), a, xu, xv);
            curve.D1(*k + dt * (nodes(i) + 1.), b, db);
            auto normal = gp_Vec(a, b).Crossed(
                (xu * tangent.X() + xv * tangent.Y() + db) * 0.5);
            auto axis = xu.Crossed(xv);
            if (axis.SquareMagnitude() > 1.e-30)
              accumulate(gp_Pnt((a.XYZ() + b.XYZ()) * 0.5), normal, dw * sign,
                         dw * normal.Dot(axis.Normalized()));
          }
          if (tangent.Y() == 0. || uv.X() == u0)
            continue;
          double lo = std::min(u0, uv.X()), hi = std::max(u0, uv.X());
          auto strip = [&](double end) {
            double du = .5 * (end - lo);
            double scale = dw * du * tangent.Y() * (uv.X() < u0 ? -1 : 1);
            for (int j = 1; j <= order; ++j) {
              gp_Pnt p;
              gp_Vec xu, xv;
              surface.D1(lo + du * (1. + nodes(j)), uv.Y(), p, xu, xv);
              auto normal = xu.Crossed(xv);
              double w = weights(j) * scale;
              accumulate(p, normal, w * sign, w * normal.Magnitude());
            }
            lo = end;
          };
          for (int j = 2; j < us.Upper() && us(j) < hi; ++j)
            if (us(j) > lo) strip(us(j));
          strip(hi);
        }
      }
    }
  }
  check(sum[0] > 0., Status::Measurement, "nonpositive integrated volume");
  return {sum[0], sum[1],
          ref.Translated(gp_Vec(sum[2], sum[3], sum[4]) / sum[0])};
}
