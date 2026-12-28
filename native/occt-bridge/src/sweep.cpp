#include "internal.hxx"
#include "spline_travel.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <Bnd_Box.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepLib.hxx>
#include <BRepOffsetAPI_MakePipe.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <Geom_BSplineCurve.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Builder.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <Geom_BezierSurface.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>
#include <array>
#include <iterator>
#include <math_Matrix.hxx>

namespace {
constexpr double pi = 3.14159265358979323846;

// Lines and circles have constant parameter speed. Transport local X by the
// signed rotation of each arc, not by a fresh world-axis projection per span.
struct Span {
  BRepAdaptor_Curve curve;
  double begin, length, angle;
  gp_Dir x;
  std::shared_ptr<SplineTravel> travel;
  double curvatureBound() const { return travel ? travel->bound : angle / length; }
  double fraction(double s) const {
    return std::clamp((s - begin) / length, 0., 1.);
  }
  gp_Dir transport(double f) const {
    if (travel) return travel->transport(f * length);
    return angle ? x.Rotated(curve.Circle().Axis(), angle * f) : x;
  }
  gp_Pnt sample(double s, gp_Vec &tangent) const {
    gp_Pnt pos;
    curve.D1(travel ? travel->parameter(fraction(s) * length) : curve.FirstParameter() + fraction(s) *
                 (curve.LastParameter() - curve.FirstParameter()), pos, tangent);
    tangent.Normalize();
    return pos;
  }
};
struct Spine {
  TopoDS_Wire wire;
  double length = 0;
  std::vector<Span> spans;
  const Span &at(double t) const {
    auto it = std::upper_bound(spans.begin(), spans.end(), t * length,
                               [](double s, const Span &v) { return s < v.begin; });
    return *std::prev(it);
  }
  bool planar(const Policy &p) const {
    for (const auto &span : spans) {
      if (!span.angle)
        continue;
      const auto axis = span.curve.Circle().Axis();
      const gp_Pln plane(axis.Location(), axis.Direction());
      for (const auto &other : spans) {
        if (!plane.Contains(other.curve.Value(other.curve.FirstParameter()), p.fuzzy) ||
            (other.angle && !other.curve.Circle().Axis().Direction().IsParallel(axis.Direction(), p.direction)))
          return false;
      }
      return true;
    }
    return false;
  }
  void breaks(std::set<double> &cuts, bool includeKnots = false) const {
    for (const auto &span : spans) {
      if (span.travel && includeKnots) {
        for (double s : span.travel->knots) {
          const auto t = s / length;
          const auto next = cuts.lower_bound(t - 1.e-12);
          if (next == cuts.end() || *next > t + 1.e-12) cuts.insert(t);
        }
      }
      const auto t = span.begin / length;
      const auto next = cuts.lower_bound(t - 1.e-14);
      if (next == cuts.end() || *next > t + 1.e-14)
        cuts.insert(t);
    }
  }
};

size_t count(double n, size_t max) {
  check(n >= 1 && n <= double(max) && n == std::floor(n), Status::Feature,
        "invalid sweep count");
  return size_t(n);
}

// The old sweep layout ends at the last segment. V2 guided_sweep prefixes
// each path with its segment count, so guide data cannot bleed into the spine.
Spine readPath(const Data &args, size_t &i, gp_Vec x, bool closed,
               const Policy &p, bool legacy = false) {
  const size_t n = legacy ? 128 : count(args.at(i++), 128);
  auto point = [&]() {
    gp_Pnt v(args.at(i), args.at(i + 1), args.at(i + 2));
    i += 3;
    return v;
  };
  const auto start = point();
  gp_Pnt last = start;
  gp_Dir first, previous;
  BRepBuilderAPI_MakeWire builder;
  Spine spine;
  while (spine.spans.size() < n && (!legacy || i < args.size())) {
    const double kind = args.at(i++);
    check(kind == 0 || kind == 1 || (kind == 3 && spine.spans.empty() && (legacy || n == 1)),
          Status::Feature, "expected line, arc or a single function path");
    auto next = kind == 3 ? start : point();
    check(kind == 3 || last.Distance(next) > p.length, Status::Feature,
          "zero length path segment");
    TopoDS_Edge edge;
    if (kind == 3) {
      edge = splineEdge(args, i, start, p);
      check(!legacy || i == args.size(), "trailing spline path data");
      BRepAdaptor_Curve c(edge);
      next = c.Value(c.LastParameter());
    } else if (kind) {
      auto end = point();
      check(next.Distance(end) > p.length && last.Distance(end) > p.length,
            Status::Feature, "coincident path arc points");
      GC_MakeArcOfCircle arc(last, next, end);
      check(arc.IsDone(), Status::Feature, "invalid path arc");
      edge = BRepBuilderAPI_MakeEdge(arc.Value()).Edge();
      next = end;
    } else {
      edge = BRepBuilderAPI_MakeEdge(last, next).Edge();
    }
    BRepAdaptor_Curve curve(edge);
    gp_Pnt pos;
    gp_Vec tangent;
    curve.D1(curve.FirstParameter(), pos, tangent);
    const gp_Dir z(tangent);
    if (spine.spans.empty()) {
      first = z;
      if (x.SquareMagnitude() == 0)
        x = std::abs(z.X()) < 0.99 ? gp_Vec(gp::DX()) : gp_Vec(gp::DY());
      check(!z.IsParallel(gp_Dir(x), p.direction), Status::Feature,
            "sweep xdir parallel to tangent");
    } else if (!previous.IsEqual(z, p.direction)) {
      throw BridgeError(Status::Feature, "path is not tangent at segment " +
                                             std::to_string(spine.spans.size() + 1));
    }
    double range = curve.LastParameter() - curve.FirstParameter();
    spine.spans.push_back({curve, spine.length, tangent.Magnitude() * range,
                           kind == 1 ? range : 0., gp_Ax3(last, z, gp_Dir(x)).XDirection(), {}});
    auto &span = spine.spans.back();
    if (kind == 3) {
      span.travel = std::make_shared<SplineTravel>(curve, span.x);
      span.length = span.travel->total();
      check(span.length > p.length, Status::Feature, "degenerate spline path");
    }
    spine.length += span.length;
    x = gp_Vec(span.transport(1.));
    curve.D1(curve.LastParameter(), pos, tangent);
    previous = gp_Dir(tangent);
    builder.Add(edge);
    check(builder.IsDone(), Status::Feature, "disconnected path");
    last = next;
  }
  check(!spine.spans.empty() && (!legacy || i == args.size()), Status::Feature,
        "expected 1..128 path segments");
  if (closed)
    check(start.Distance(last) <= p.fuzzy && first.IsEqual(previous, p.direction),
          Status::Feature, "closed path must return to start with matching tangent");
  else
    check(start.Distance(last) > p.length, Status::Feature,
          "open path returns to start; specify closed=true");
  spine.wire = builder.Wire();
  check(indexOf(spine.wire, TopAbs_VERTEX).Extent() ==
            int(spine.spans.size()) + (closed ? 0 : 1), Status::Feature,
        "repeated path vertices");
  return spine;
}

void localXY(const TopoDS_Face &profile, const Policy &p) {
  auto plane = BRepAdaptor_Surface(profile).Plane();
  check(plane.Axis().Direction().IsParallel(gp::DZ(), p.direction) &&
            plane.Contains(gp::Origin(), p.fuzzy),
        Status::Feature, "sweep profile must use local XY");
}

struct Route {
  Spine spine, guide;
  double twist;
  bool closed, smooth;
  Data stations;
  const Policy &p;

  gp_Ax3 frame(double t) const {
    const auto &span = spine.at(t);
    const auto s = t * spine.length;
    gp_Vec tangent;
    const auto origin = span.sample(s, tangent);
    gp_Vec x(span.transport(span.fraction(s)));
    if (guide.length) {
      gp_Vec unused;
      x = gp_Vec(origin, guide.at(t).sample(t * guide.length, unused));
      x -= tangent * x.Dot(tangent);
      check(x.Magnitude() > p.length, Status::Feature,
            "guide projection vanishes in the normal plane");
    }
    x.Rotate(gp_Ax1(origin, gp_Dir(tangent)), t * twist);
    return gp_Ax3(origin, gp_Dir(tangent), gp_Dir(x));
  }

  // Bound the distance of F=(Q-P) cross T from its midpoint using F'.
  // P' cross T vanishes. For parallel lines the tighter derivative is zero.
  // Bisect until a guide crossing between sample sites is also excluded.
  bool resolved(double a, double b) const {
    const auto mid = (a + b) * .5, h = (b - a) * .5;
    const auto &span = spine.at(mid);
    double turn = spine.length * span.curvatureBound();
    if (h * (turn + std::abs(twist)) > .6)
      return false;
    if (!guide.length)
      return true;
    const auto &rail = guide.at(mid);
    const double bend = guide.length * rail.curvatureBound();
    if (h * bend > .6)
      return false;
    gp_Vec t, u;
    const gp_Vec delta(span.sample(mid * spine.length, t),
                       rail.sample(mid * guide.length, u));
    double bound = guide.length * (u.Crossed(t).Magnitude() + h * (bend + turn)) +
                   turn * (delta.Magnitude() + h * (guide.length + spine.length));
    return delta.Crossed(t).Magnitude() > p.length + h * bound;
  }
};

// One rational quadratic per <= 90 degree conic arc; lines stay linear.
// The starting vertex and traversal order carry correspondence, even when
// a rotation by a symmetry angle would make a nearest-point match ambiguous.
struct Arc {
  std::array<gp_Pnt, 4> poles;
  double weight, angle;
  bool cubic = false;
  int size() const { return cubic ? 4 : angle == 0 ? 2 : 3; }
};
using Loop = std::vector<Arc>;
Loop profileLoop(const TopoDS_Face &face, const Policy &p, int intervals) {
  localXY(face, p);
  check(indexOf(face, TopAbs_WIRE).Extent() == 1, Status::Feature,
        "expected one boundary per sweep track");
  Loop loop;
  auto wire = BRepTools::OuterWire(face);
  int visited = 0;
  for (BRepTools_WireExplorer it(wire); it.More(); it.Next()) {
    ++visited;
    auto edge = it.Current();
    BRepAdaptor_Curve curve(edge);
    double a = curve.FirstParameter(), b = curve.LastParameter();
    if (edge.Orientation() == TopAbs_REVERSED)
      std::swap(a, b);
    auto type = curve.GetType();
    if (type == GeomAbs_Line) {
      loop.push_back({{curve.Value(a), curve.Value(b), {}}, 1., 0.});
      continue;
    }
    if (type == GeomAbs_BSplineCurve) {
      // Every fitted section uses dyadic uniform knots. The finest grid is
      // the union of all station knots. Hermite-to-Bezier is exact per span.
      check(intervals > 0 && curve.Degree() == 3 && !curve.IsRational(),
            Status::Feature, "expected a cubic function section");
      const double h = (b - a) / intervals;
      for (int j = 0; j < intervals; ++j) {
        gp_Pnt left, right;
        gp_Vec d0, d1;
        curve.D1(a + j*h, left, d0);
        curve.D1(a + (j + 1)*h, right, d1);
        loop.push_back({{left, left.Translated(d0 * (h/3.)),
                          right.Translated(d1 * (-h/3.)), right}, 1., 0., true});
      }
      continue;
    }
    check(type == GeomAbs_Circle || type == GeomAbs_Ellipse, Status::Feature,
          "sweep supports lines, conics and fitted cubic sections");
    auto center = type == GeomAbs_Circle ? curve.Circle().Location()
                                          : curve.Ellipse().Location();
    const int pieces = std::max(1, int(std::ceil(std::abs(b - a) * 2 / pi - 1.e-12)));
    const auto angle = (b - a) / pieces, w = std::cos(angle * .5);
    for (int j = 0; j < pieces; ++j) {
      const auto mid = curve.Value(a + (j + .5) * angle);
      const auto pole = center.Translated(gp_Vec(center, mid) / w);
      loop.push_back({{curve.Value(a + j * angle), pole,
                       curve.Value(a + (j + 1) * angle)}, w, angle});
    }
  }
  check(visited > 0 && visited == indexOf(wire, TopAbs_EDGE).Extent(),
        Status::Feature, "incomplete sweep boundary");
  return loop;
}

// Interpolate only along the spine. U remains an exact rational profile.
// Each panel is an OCCT surface, not a strip of chords or a polygonal loft.
constexpr int degree = 8;
math_Matrix interpolation() {
  math_Matrix basis(0, degree, 0, degree);
  for (int j = 0; j <= degree; ++j) {
    const double f = double(j) / degree;
    double choose = 1.;
    for (int k = 0; k <= degree; ++k) {
      basis(j, k) = choose * std::pow(f, k) * std::pow(1 - f, degree - k);
      choose *= double(degree - k) / (k + 1);
    }
  }
  basis.Invert();
  return basis;
}

struct Panel {
  const Route &route;
  const Loop &from, &to;
  double start, end;
  BRepBuilderAPI_Sewing &sew;
  BRepBuilderAPI_MakeWire &inlet, &outlet;
  size_t &budget;

  gp_Pnt position(size_t edge, int k, const gp_Ax3 &frame, double t) const {
    const auto &p = from[edge].poles[k], &q = to[edge].poles[k];
    double f = (t - start) / (end - start);
    if (route.smooth)
      f = f * f * (3. - 2. * f);
    const auto xy = p.XYZ() * (1. - f) + q.XYZ() * f;
    return frame.Location().Translated(gp_Vec(frame.XDirection()) * xy.X() +
                                       gp_Vec(frame.YDirection()) * xy.Y());
  }

  // On a bend a section must stay on the positive side of the axis.
  // Every intermediate radial direction is a positive combination of the
  // two endpoint directions (panel turn < pi). Test both half spaces over
  // the complete patch: convex hull in V, quadratic numerator minimum in U.
  bool clearsBend(const Span &span, const NCollection_Array2<gp_Pnt> &poles,
                  double weight, double a, double b) const {
    if (span.travel) {
      for (double t : {a, (a+b)*.5, b}) {
        gp_Vec tangent;
        const double s = t * route.spine.length;
        const auto center = span.sample(s, tangent);
        const auto bend = span.travel->bend(s);
        for (int k = 1; k <= poles.UpperRow(); ++k) {
          for (int j = 1; j <= poles.UpperCol(); ++j)
            if (gp_Vec(center, poles(k, j)).Dot(bend) >= 1 - route.p.direction) return false;
        }
      }
      return true;
    }
    if (!span.angle)
      return true;
    auto center = span.curve.Circle().Location();
    for (double t : {a, b}) {
      gp_Vec unused;
      const auto radial = gp_Vec(center, span.sample(t * route.spine.length, unused)).Normalized();
      for (int j = 1; j <= degree + 1; ++j) {
        auto gap = [&](int k) {
          return gp_Vec(center, poles(k, j)).Dot(radial) - route.p.length;
        };
        const double left = gap(1), right = gap(poles.UpperRow());
        if (!(left > 0 && right > 0))
          return false;
        if (poles.UpperRow() == 4 && (gap(2) <= 0 || gap(3) <= 0))
          return false;
        if (poles.UpperRow() == 3 && gap(2) * weight <= -std::sqrt(left * right))
          return false;
      }
    }
    return true;
  }

  void build(double a, double b, int depth = 0) const {
    check(depth <= 24 && (b - a) * route.spine.length > route.p.length,
          Status::Feature, "guide degeneracy or unresolved sweep interval");
    auto split = [&]() {
      const auto m = (a + b) * .5;
      build(a, m, depth + 1);
      build(m, b, depth + 1);
    };
    if (!route.resolved(a, b))
      return split();
    check(budget >= from.size(), Status::Budget, "sweep panel budget exceeded");
    static const auto inverse = interpolation();
    std::array<gp_Ax3, 2 * degree + 1> frames;
    auto at = [&](int j) {
      return j == 2 * degree ? b : a + (b - a) * j / (2 * degree);
    };
    for (int j = 0; j <= 2 * degree; ++j)
      frames[j] = route.frame(at(j));
    std::vector<occ::handle<Geom_BezierSurface>> patches;
    const auto &span = route.spine.at((a + b) / 2);
    for (size_t i = 0; i < from.size(); ++i) {
      const auto n = from[i].size();
      NCollection_Array2<gp_Pnt> poles(1, n, 1, degree + 1);
      NCollection_Array2<double> weights(1, n, 1, degree + 1);
      for (int k = 0; k < n; ++k) {
        std::array<gp_Pnt, degree + 1> values;
        for (int j = 0; j <= degree; ++j)
          values[j] = position(i, k, frames[2 * j], at(2 * j));
        // Work relative to a local origin to avoid translation amplification.
        for (int j = 0; j <= degree; ++j) {
          gp_Vec delta;
          for (int l = 1; l <= degree; ++l)
            delta += gp_Vec(values[0], values[l]) * inverse(j, l);
          poles(k + 1, j + 1) = j == 0 || j == degree ? values[j] : values[0].Translated(delta);
          weights(k + 1, j + 1) = k == 1 ? from[i].weight : 1.;
        }
        // Independent half-step witnesses on every profile control trajectory.
        // Positive rational weights bound the error on the whole section.
        for (int j = 1; j < 2 * degree; j += 2) {
          std::array<gp_XYZ, degree + 1> work;
          for (int l = 0; l <= degree; ++l)
            work[l] = poles(k + 1, l + 1).XYZ();
          double u = double(j) / (2 * degree);
          for (int m = degree; m > 0; --m)
            for (int l = 0; l < m; ++l)
              work[l] = work[l] * (1. - u) + work[l + 1] * u;
          if (gp_Pnt(work[0]).Distance(position(i, k, frames[j], at(j))) > route.p.fuzzy * .1)
            return split();
        }
      }
      if (!clearsBend(span, poles, from[i].weight, a, b)) {
        check(depth < 16, Status::Feature, "sweep section folds at bend radius");
        return split();
      }
      patches.emplace_back(new Geom_BezierSurface(poles, weights));
    }
    budget -= patches.size();
    for (const auto &patch : patches) {
      sew.Add(BRepBuilderAPI_MakeFace(patch, route.p.fuzzy).Face());
      if (!route.closed) {
        if (a == 0)
          inlet.Add(BRepBuilderAPI_MakeEdge(patch->VIso(0.)).Edge());
        if (b == 1)
          outlet.Add(BRepBuilderAPI_MakeEdge(patch->VIso(1.)).Edge());
      }
    }
  }
};

TopoDS_Shape buildTrack(const Route &route, const std::vector<Loop> &rows,
                        const std::set<double> &cuts, TrackBoundary *boundary,
                        size_t &budget) {
  BRepBuilderAPI_Sewing sew(route.p.fuzzy);
  BRepBuilderAPI_MakeWire inlet, outlet;
  for (auto it = std::next(cuts.begin()); it != cuts.end(); ++it) {
    const double a = *std::prev(it), b = *it;
    auto index = std::upper_bound(route.stations.begin(), route.stations.end(), a)
                 - route.stations.begin() - 1;
    const bool fixed = rows.size() == 1;
    const auto &from = rows[index], &to = rows[fixed ? 0 : index + 1];
    Panel panel{route, from, to, route.stations[index],
                fixed ? 1. : route.stations[index + 1], sew, inlet, outlet, budget};
    panel.build(a, b);
  }
  if (!route.closed) {
    for (auto wire : {&inlet, &outlet}) {
      check(wire->IsDone() && BRep_Tool::IsClosed(wire->Wire()),
            Status::Feature, "sweep end loop failed to close");
      sew.Add(BRepBuilderAPI_MakeFace(wire->Wire(), true).Face());
    }
  }
  sew.Perform();
  const auto &skin = sew.SewedShape();
  check(!skin.IsNull() && skin.ShapeType() == TopAbs_SHELL &&
            sew.NbFreeEdges() == 0 && sew.NbMultipleEdges() == 0,
        Status::Feature, "sweep seam is open or non-manifold");
  auto solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(skin)).Solid();
  check(BRepLib::OrientClosedSolid(solid), Status::Topology, "cannot orient sweep");
  if (boundary) {
    BRep_Builder builder;
    builder.MakeCompound(boundary->walls);
    int caps = 0;
    for (TopExp_Explorer it(solid, TopAbs_FACE); it.More(); it.Next()) {
      const auto face = TopoDS::Face(it.Current());
      if (BRepAdaptor_Surface(face).GetType() == GeomAbs_Plane)
        (caps++ == 0 ? boundary->first : boundary->last) = face;
      else
        builder.Add(boundary->walls, face);
    }
    check(caps == (route.closed ? 0 : 2), Status::Topology, "missing sweep caps");
  }
  return solid;
}
TopoDS_Shape constantPipe(const Spine &spine, const TopoDS_Face &profile) {
  const auto &first = spine.spans.front();
  gp_Vec tangent;
  auto start = first.sample(0, tangent);
  gp_Trsf frame;
  frame.SetDisplacement(gp_Ax3(), gp_Ax3(start, gp_Dir(tangent), first.x));
  auto section = BRepBuilderAPI_Transform(profile, frame, true).Shape();
  // A straight fitted path has no Frenet normal. Avoid unstable pipe seams
  // only when every control point advances along the same straight line.
  if (spine.spans.size() == 1 && first.travel) {
    const auto curve = first.curve.BSpline();
    const gp_Vec delta(start, curve->EndPoint());
    bool straight = !curve->IsPeriodic() && delta.SquareMagnitude() > 0.;
    for (int i = 2; straight && i <= curve->NbPoles(); ++i) {
      const gp_Vec step(curve->Pole(i - 1), curve->Pole(i));
      straight = step.Dot(delta) > 0. &&
                 step.Crossed(delta).Magnitude() <= 1.e-12 * step.Magnitude() * delta.Magnitude();
    }
    if (straight)
      return BRepPrimAPI_MakePrism(section, delta).Shape();
  }
  BRepOffsetAPI_MakePipe sweep(spine.wire, section);
  check(sweep.IsDone(), Status::Feature, "sweep failed");
  return sweep.Shape();
}

} // namespace

// Keep legacy operation 35 and its exact MakePipe construction unchanged.
TopoDS_Shape sweepSolid(const TopoDS_Face &profile, const Data &args,
                        const Policy &p) {
  size_t i = 3;
  auto spine = readPath(args, i, gp_Vec(args.at(0), args.at(1), args.at(2)), false, p, true);
  localXY(profile, p);
  return constantPipe(spine, profile);
}

// V2 operation 46: xdir[3], closed, twist degrees, smooth, station count,
// station fractions, counted spine, optional counted guide. Faces are row-major.
static Route readRoute(const Data &args, const Policy &p) {
  check(args.size() >= 7 && std::all_of(args.begin(), args.end(), [](double v) {
          return std::isfinite(v);
        }), Status::Feature, "invalid sweep data");
  const gp_Vec x(args[0], args[1], args[2]);
  const size_t n = count(args[6], 32);
  check((args[3] == 0 || args[3] == 1) && (args[5] == 0 || args[5] == 1) &&
            std::abs(args[4]) <= 1440 && args.size() >= 7 + n,
        Status::Feature, "invalid sweep section matrix or options");
  Route route{{}, {}, args[4] * pi / 180, args[3] != 0, args[5] != 0,
              Data(args.begin() + 7, args.begin() + 7 + n), p};
  const auto &ts = route.stations;
  check(ts.front() == 0 && (n == 1 ? !route.smooth : !route.closed && ts.back() == 1),
        Status::Feature, "invalid sweep station endpoints");
  size_t i = 7 + n;
  route.spine = readPath(args, i, x, route.closed, p);
  if (i < args.size()) {
    check(x.SquareMagnitude() == 0, Status::Feature, "guide conflicts with xdir");
    route.guide = readPath(args, i, gp_Vec(), route.closed, p);
  }
  check(i == args.size(), Status::Feature, "trailing sweep path data");
  for (size_t j = 1; j < n; ++j)
    check((ts[j] - ts[j - 1]) * route.spine.length > p.length,
          Status::Feature, "stations are reversed or too close");
  if (route.closed) {
    const auto start = route.frame(0), end = route.frame(1);
    if (!start.XDirection().IsEqual(end.XDirection(), p.direction)) {
      double delta = end.XDirection().AngleWithRef(start.XDirection(), start.Direction());
      double total = (route.twist + delta) * 180 / pi;
      if (std::abs(total) > 1440.) total -= std::copysign(360., total);
      throw BridgeError(Status::Feature, "closed path has residual seam rotation " +
                        std::to_string(-delta * 180 / pi) + " degrees; use twist=" +
                        std::to_string(total));
    }
  }
  return route;
}

// Read the same analytic curves and design frames as sweep. The uniform
// samples supplement (never replace) section stations and curve boundaries.
Data pathInfo(const Data &args, const Policy &p) {
  const size_t samples = count(args.at(0), 128);
  check(samples >= 2, Status::Feature, "expected at least two samples");
  const auto route = readRoute(Data(args.begin() + 1, args.end()), p);
  const auto &spine = route.spine;
  Bnd_Box box;
  BRepBndLib::AddOptimal(spine.wire, box, false, false);
  Data out{spine.length, route.guide.length, 0, 0, 0, 0, 0, 0, double(spine.spans.size())};
  box.Get(out[2], out[3], out[4], out[5], out[6], out[7]);
  auto xyz = [&](const auto &v) { out.insert(out.end(), {v.X(), v.Y(), v.Z()}); };
  for (const auto &span : spine.spans) {
    out.push_back(span.length);
    out.push_back(span.travel && span.travel->curvature > 1.e-14 ? 1. / span.travel->curvature :
                  span.angle ? span.curve.Circle().Radius() : 0.);
    xyz(span.curve.Value(span.curve.FirstParameter()));
    xyz(span.curve.Value(span.curve.LastParameter()));
  }
  std::set<double> cuts(route.stations.begin(), route.stations.end());
  spine.breaks(cuts);
  route.guide.breaks(cuts);
  for (size_t i = 0; i < samples; ++i) {
    const double t = double(i) / double(samples - 1);
    const auto next = cuts.lower_bound(t - 1.e-14);
    if (next == cuts.end() || *next > t + 1.e-14 || i + 1 == samples)
      cuts.insert(t);
  }
  for (double t : cuts) {
    const auto f = route.frame(t);
    out.push_back(t);
    xyz(f.Location());
    xyz(f.XDirection());
    xyz(f.YDirection());
    // Signed roll relative to parallel transport, wrapped to +/-180 degrees.
    const auto &span = spine.at(t);
    const gp_Vec ref(span.transport(span.fraction(t * spine.length)));
    const gp_Vec x(f.XDirection());
    out.push_back(std::atan2(ref.Crossed(x).Dot(gp_Vec(f.Direction())), ref.Dot(x)) * 180 / pi);
    if (span.travel)
      out.push_back(span.travel->bend(t * spine.length).Magnitude());
  }
  return out;
}

TopoDS_Shape guidedSweep(const std::vector<TopoDS_Face> &faces, const Data &args,
                         const Policy &p) {
  const auto route = readRoute(args, p);
  const auto &ts = route.stations;
  const size_t n = ts.size(), width = faces.size() / n;
  check(width >= 1 && width <= 64 && width * n == faces.size(),
        Status::Feature, "invalid sweep section matrix or options");
  // Retain analytic cylinders/tori for untwisted planar loops.
  if (route.closed && !route.guide.length && !route.twist && route.spine.planar(p)) {
    // A closed hollow pipe needs two distinct shells, not an open pipe's
    // perforated cap. Sweep each boundary, then verify and cut the passages.
    auto closedTrack = [&](size_t j, TrackBoundary *boundary) {
      localXY(faces[j], p);
      check(indexOf(faces[j], TopAbs_WIRE).Extent() == 1, Status::Feature,
            "expected one boundary per sweep track");
      auto body = constantPipe(route.spine, faces[j]);
      if (boundary) {
        BRep_Builder builder;
        builder.MakeCompound(boundary->walls);
        for (TopExp_Explorer it(body, TopAbs_FACE); it.More(); it.Next())
          builder.Add(boundary->walls, it.Current());
      }
      return body;
    };
    return width == 1 ? closedTrack(0, nullptr)
                      : cutTracks(width, closedTrack, p, "sweep");
  }
  // Station positions take precedence over roundoff at analytic joins.
  std::set<double> cuts(ts.begin(), ts.end());
  cuts.insert(1.);
  route.spine.breaks(cuts, true);
  route.guide.breaks(cuts, true);
  size_t budget = 2048;
  auto track = [&](size_t j, TrackBoundary *boundary) {
    std::vector<Loop> rows;
    int intervals = 0;
    for (size_t k = j; k < faces.size(); k += width) {
      for (TopExp_Explorer it(faces[k], TopAbs_EDGE); it.More(); it.Next()) {
        BRepAdaptor_Curve c(TopoDS::Edge(it.Current()));
        if (c.GetType() == GeomAbs_BSplineCurve)
          intervals = std::max(intervals, c.BSpline()->NbKnots() - 1);
      }
    }
    check(size_t(intervals) * (cuts.size() - 1) <= budget, Status::Budget,
          "sweep panel budget exceeded");
    for (size_t k = j; k < faces.size(); k += width) {
      auto loop = profileLoop(faces[k], p, intervals);
      if (!rows.empty()) {
        const auto &before = rows.back();
        check(loop.size() == before.size(), Status::Feature,
              "stations must have matching edges");
        for (size_t e = 0; e < loop.size(); ++e) {
          const auto &a = before[e], &b = loop[e];
          check(a.size() == b.size() && std::abs(a.angle - b.angle) < 1.e-12 &&
                    gp_Vec(a.poles[0], a.poles[1]).Dot(gp_Vec(b.poles[0], b.poles[1])) > 0,
                Status::Feature, "station edges differ in type, arc span or direction; use twist for rotation");
        }
      }
      rows.push_back(std::move(loop));
    }
    return buildTrack(route, rows, cuts, boundary, budget);
  };
  return width == 1 ? track(0, nullptr) : cutTracks(width, track, p, "sweep");
}
