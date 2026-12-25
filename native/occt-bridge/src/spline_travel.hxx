#pragma once
#include "internal.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <Geom_BSplineCurve.hxx>

// A rotation-minimizing frame and invertible arc-length map on a cubic
// spline. Integrate separately on every polynomial span, not in raw t.
class SplineTravel {
  struct Node {
    double u, s;
    gp_Dir x;
  };
  BRepAdaptor_Curve curve;
  std::vector<Node> nodes;

  double speed(double t) const {
    gp_Pnt p;
    gp_Vec v;
    curve.D1(t, p, v);
    return v.Magnitude();
  }
  double length(double a, double b) const {
    // Five-point Gauss rule on an interval of <= 1.5% speed variation.
    const double m = (a + b) * .5, h = (b - a) * .5;
    auto pair = [&](double f) { return speed(m - h*f) + speed(m + h*f); };
    return h * (0.5688888888888889 * speed(m) +
                0.4786286704993665 * pair(0.5384693101056831) +
                0.2369268850561891 * pair(0.9061798459386640));
  }
  gp_Vec derivative(double t, const gp_Vec &x) const {
    gp_Pnt p;
    gp_Vec v, a;
    curve.D2(t, p, v, a);
    // X' = -T * (X dot T'); no rotation about the tangent.
    const auto tangent = v.Normalized();
    return tangent * (-x.Dot(a - tangent * a.Dot(tangent)) / v.Magnitude());
  }
  gp_Dir advance(const Node &start, double t) const {
    if (t == start.u) return start.x;
    double h = t - start.u, m = (t + start.u) * .5;
    gp_Vec x(start.x);
    const auto a = derivative(start.u, x), b = derivative(m, x + a * (.5*h));
    const auto c = derivative(m, x + b * (.5*h)), d = derivative(t, x + c*h);
    x += (a + (b + c)*2. + d) * (h / 6.);
    gp_Pnt p;
    gp_Vec v;
    curve.D1(t, p, v);
    return gp_Ax3(p, gp_Dir(v), gp_Dir(x)).XDirection();
  }
  void append(double a, double b, int depth = 0) {
    check(nodes.size() < 65536, Status::Budget, "spline travel budget exceeded");
    check(depth <= 24, Status::Feature,
          "spline has singular tangent or excessive curvature");
    gp_Pnt p;
    gp_Vec v0, v1, d0, d1;
    curve.D2(a, p, v0, d0);
    curve.D2(b, p, v1, d1);
    // D2 is affine on a cubic span, so this also bounds the unsampled D2.
    const double acceleration = std::max(d0.Magnitude(), d1.Magnitude());
    const double low = v0.Magnitude() - (b - a)*acceleration;
    if (low <= 1.e-10 || (b - a)*acceleration > .015*low) {
      const double m = (a + b) * .5;
      append(a, m, depth + 1);
      append(m, b, depth + 1);
      return;
    }
    bound = std::max(bound, acceleration / (low * low));
    for (const auto &pair : {std::make_pair(v0, d0), std::make_pair(v1, d1)}) {
      auto v = pair.first;
      curvature = std::max(curvature, v.Crossed(pair.second).Magnitude() /
                                         (v.SquareMagnitude() * v.Magnitude()));
    }
    const auto &prev = nodes.back();
    nodes.push_back({b, prev.s + length(a, b), advance(prev, b)});
  }
  const Node &before(double s) const {
    auto it = std::upper_bound(nodes.begin(), nodes.end(), s,
                               [](double x, const Node &n) { return x < n.s; });
    return *std::prev(it);
  }
public:
  double bound = 0, curvature = 0;
  Data knots;
  SplineTravel(const BRepAdaptor_Curve &c, gp_Dir x) : curve(c) {
    nodes.push_back({0., 0., x});
    auto spline = curve.BSpline();
    for (int i = 2; i <= spline->NbKnots(); ++i) {
      append(spline->Knot(i-1), spline->Knot(i));
      knots.push_back(nodes.back().s);
    }
  }
  double total() const { return nodes.back().s; }
  double parameter(double s) const {
    if (s >= total()) return 1.;
    const auto &a = before(s);
    const auto &b = nodes[&a - nodes.data() + 1];
    double t = a.u + (b.u - a.u) * (s - a.s) / (b.s - a.s);
    for (int i = 0; i < 4; ++i) {
      double residual = length(a.u, t) - (s - a.s);
      if (std::abs(residual) < 1.e-12) break;
      t = std::clamp(t - residual / speed(t), a.u, b.u);
    }
    return t;
  }
  gp_Dir transport(double s) const { return advance(before(s), parameter(s)); }
  gp_Vec bend(double s) const {
    gp_Pnt p;
    gp_Vec v, a;
    curve.D2(parameter(s), p, v, a);
    return (a - v * (v.Dot(a)/v.SquareMagnitude())) / v.SquareMagnitude();
  }
};
