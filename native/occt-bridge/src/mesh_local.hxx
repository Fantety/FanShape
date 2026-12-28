// Display candidates only. Never update a face of the source model. The
// per-face scratch and detached triangulations live for one native call.
#include <BRepGProp.hxx>
#include <BRepTools.hxx>
#include <GProp_GProps.hxx>
#include <Geom_Surface.hxx>
#include <Poly_Triangulation.hxx>
#include <array>
#include <chrono>
#include <map>
#include <set>

namespace {
using Triangulation = occ::handle<Poly_Triangulation>;
struct Evidence {
  double before = -1, parametric = -1, spatial = -1, u = 0, v = 0,
         residual = -1;
  int kind = 0, rounds = 0, fallback = 0, added = 0;
  void write(Data &out) const {
    out.insert(out.end(),
               {before, parametric, spatial, u, v, residual, double(kind),
                double(rounds), double(fallback), double(added)});
  }
};

// Squared distance to the closed triangle, not to the infinite support plane.
// This is a sampled one-sided spatial error, NOT a certified Hausdorff bound.
static double triangleDistance(const gp_Pnt &p, const gp_Pnt q[3]) {
  const gp_Vec n = gp_Vec(q[0], q[1]).Crossed(gp_Vec(q[0], q[2]));
  double best = p.SquareDistance(q[0]);
  bool interior = true;
  for (int k = 0; k < 3; ++k) {
    const gp_Vec edge(q[k], q[(k + 1) % 3]), delta(q[k], p);
    if (edge.SquareMagnitude() == 0.)
      continue;
    interior &= n.Dot(edge.Crossed(delta)) >= 0.;
    const double t =
        std::clamp(edge.Dot(delta) / edge.SquareMagnitude(), 0., 1.);
    best = std::min(best, (delta - edge * t).SquareMagnitude());
  }
  if (!interior || n.SquareMagnitude() == 0.)
    return best;
  double h = gp_Vec(q[0], p).Dot(n);
  return h * h / n.SquareMagnitude();
}

static bool analyze(const TopoDS_Face &face, const TopLoc_Location &loc,
                    const Triangulation &tri, Evidence &out) {
  if (!tri->HasUVNodes() || tri->NbTriangles() > 65536 ||
      tri->NbNodes() > 196608 || !std::isfinite(tri->Deflection()))
    return false;
  TopLoc_Location frame;
  auto surface = BRep_Tool::Surface(face, frame);
  if (surface.IsNull() || frame != loc)
    return false;
  Evidence e;
  e.before = tri->Deflection();
  for (int i = 1; i <= tri->NbNodes(); ++i) {
    const auto uv = tri->UVNode(i);
    double d = tri->Node(i).Distance(surface->Value(uv.X(), uv.Y()));
    if (!std::isfinite(d))
      return false;
    e.residual = std::max(e.residual, d);
  }
  for (int i = 1; i <= tri->NbTriangles(); ++i) {
    int ids[3];
    tri->Triangle(i).Get(ids[0], ids[1], ids[2]);
    gp_Pnt q[3];
    gp_Pnt2d uv[3];
    for (int k = 0; k < 3; ++k) {
      if (ids[k] < 1 || ids[k] > tri->NbNodes())
        return false;
      q[k] = tri->Node(ids[k]);
      uv[k] = tri->UVNode(ids[k]);
    }
    auto sample = [&](int a, int b, int c, double x, double y, double z) {
      const auto t = uv[a].XY() * x + uv[b].XY() * y + uv[c].XY() * z;
      const auto point = surface->Value(t.X(), t.Y());
      const gp_Pnt linear(q[a].XYZ() * x + q[b].XYZ() * y + q[c].XYZ() * z);
      const double d = point.Distance(linear),
                   spatial = std::sqrt(triangleDistance(point, q));
      if (!std::isfinite(d) || !std::isfinite(spatial))
        return false;
      if (d > e.parametric) {
        e.parametric = d;
        e.u = t.X();
        e.v = t.Y();
      }
      e.spatial = std::max(e.spatial, spatial);
      return true;
    };
    if (!sample(0, 1, 2, 1. / 3, 1. / 3, 1. / 3))
      return false;
    for (int j = 0; j < 3; ++j) {
      for (double f : {.25, .5, .75})
        if (!sample(j, (j + 1) % 3, (j + 2) % 3, f, 1 - f, 0.))
          return false;
      if (!sample(j, (j + 1) % 3, (j + 2) % 3, .5, .25, .25))
        return false;
    }
  }
  e.kind = e.residual > .05 ? 3 : (e.spatial > .05 ? 2 : 1);
  out = e;
  return true;
}

static int missingReason(const TopoDS_Face &face) {
  try {
    if (!BRep_Tool::IsGeometric(face))
      return 8;
    double u, v, s, t;
    BRepTools::UVBounds(face, u, v, s, t);
    if (!std::isfinite(u) || !std::isfinite(v) || !std::isfinite(s) ||
        !std::isfinite(t) || u > v || s > t || Precision::IsInfinite(u) ||
        Precision::IsInfinite(v) || Precision::IsInfinite(s) ||
        Precision::IsInfinite(t))
      return 8;
    GProp_GProps props;
    BRepGProp::SurfaceProperties(face, props);
    if (!std::isfinite(props.Mass()))
      return 9;
    if (props.Mass() == 0.) {
      // Only label proven coincident straight segments; no topology is removed.
      TopExp_Explorer it(face, TopAbs_EDGE);
      std::array<gp_Pnt, 4> pts;
      for (int i = 0; i < 2; ++i) {
        if (!it.More())
          return 4;
        const auto edge = TopoDS::Edge(it.Current());
        BRepAdaptor_Curve curve(edge);
        if (curve.GetType() != GeomAbs_Line)
          return 4;
        pts[2 * i] = curve.Value(curve.FirstParameter());
        pts[2 * i + 1] = curve.Value(curve.LastParameter());
        if (edge.Orientation() == TopAbs_REVERSED)
          std::swap(pts[2 * i], pts[2 * i + 1]);
        it.Next();
      }
      if (!it.More() && pts[0].IsEqual(pts[3], Precision::Confusion()) &&
          pts[1].IsEqual(pts[2], Precision::Confusion()))
        return 5;
      return 4;
    }
    if (u == v || s == t)
      return 6;
    return props.Mass() > 0 ? 7 : 9;
  } catch (const Standard_Failure &) {
    return 9;
  }
}

// Match the renderer/bridge's corner admissibility test before replacing a
// whole face. A singularity elsewhere must not excuse new bad normals.
static int fallbackCount(const TopoDS_Face &face, const TopLoc_Location &loc,
                         const Triangulation &tri) {
  BRepLib_ToolTriangulatedShape::ComputeNormals(face, tri);
  if (!tri->HasNormals())
    return -1;
  int bad = 0;
  const auto &tr = loc.Transformation();
  for (int i = 1; i <= tri->NbTriangles(); ++i) {
    int p[3];
    tri->Triangle(i).Get(p[0], p[1], p[2]);
    if (tr.IsNegative())
      std::swap(p[1], p[2]);
    auto a = tri->Node(p[0]).Transformed(tr);
    auto flat = gp_Vec(a, tri->Node(p[1]).Transformed(tr))
                    .Crossed(gp_Vec(a, tri->Node(p[2]).Transformed(tr)));
    if (flat.SquareMagnitude() == 0.)
      continue;
    flat /= flat.Magnitude();
    for (int node : p) {
      NCollection_Vec3<float> raw;
      tri->Normal(node, raw);
      auto n = gp_Vec(raw.x(), raw.y(), raw.z()).Transformed(tr);
      if (!std::isfinite(n.Magnitude()) || n.Magnitude() <= 1.e-12 ||
          !(n.Dot(flat) > 0.))
        ++bad;
    }
  }
  return bad;
}

Triangulation refineInterior(const TopoDS_Face &face,
                             const TopLoc_Location &loc,
                             const Triangulation &original, size_t room,
                             double target, Evidence &proof) {
  if (!original->HasUVNodes() || original->Deflection() <= target || room < 2 ||
      !std::isfinite(original->Deflection()))
    return original;
  TopLoc_Location frame;
  const auto &surface = BRep_Tool::Surface(face, frame);
  if (surface.IsNull() || frame != loc)
    return original;
  const auto key = [](int a, int b) {
    return std::make_pair(std::min(a, b), std::max(a, b));
  };
  std::set<std::pair<int, int>> boundary;
  for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
    const auto &edge = TopoDS::Edge(it.Current());
    if (edge.Orientation() == TopAbs_INTERNAL)
      return original;
    const auto poly = BRep_Tool::PolygonOnTriangulation(edge, original, loc);
    if (poly.IsNull())
      return original;
    for (int j = 2; j <= poly->NbNodes(); ++j)
      boundary.insert(key(poly->Node(j - 1), poly->Node(j)));
  }
  // Cap both scratch space and growth per face. A candidate exceeding the
  // allowance leaves the previous complete triangulation intact.
  const size_t cap = std::min<size_t>(65536, original->NbTriangles() + room);
  Triangulation mesh = original;
  for (int depth = 0; depth < 2 && mesh->Deflection() > target; ++depth) {
    if (size_t(mesh->NbTriangles()) >= cap || mesh->NbNodes() > 196608)
      break;
    struct Edge {
      int direction = 0, count = 0, split = 0;
      int opposite[2] = {};
    };
    std::map<std::pair<int, int>, Edge> edges;
    for (int i = 1; i <= mesh->NbTriangles(); ++i) {
      int p[3];
      mesh->Triangle(i).Get(p[0], p[1], p[2]);
      for (int j = 0; j < 3; ++j) {
        int a = p[j], b = p[(j + 1) % 3];
        auto &e = edges[key(a, b)];
        if (a == b || ++e.count > 2)
          return mesh;
        e.opposite[e.count - 1] = p[(j + 2) % 3];
        e.direction += a < b ? 1 : -1;
      }
    }
    std::vector<std::pair<gp_Pnt2d, gp_Pnt>> added;
    for (auto &[ends, e] : edges) {
      if (e.count != 2 || boundary.count(ends))
        continue;
      if (e.direction != 0)
        return mesh;
      const auto [a, b] = ends;
      auto uvAt = [&](double f) {
        return gp_Pnt2d(mesh->UVNode(a).XY() * (1. - f) +
                        mesh->UVNode(b).XY() * f);
      };
      gp_Pnt2d uv = uvAt(.5);
      gp_Pnt exact = surface->Value(uv.X(), uv.Y());
      const gp_Pnt mid((mesh->Node(a).XYZ() + mesh->Node(b).XYZ()) * .5);
      if (mid.SquareDistance(exact) <= target * target * .64)
        continue;
      if (depth && mesh == original) {
        // A failed bisection may have worsened the cross-chord on a skinny
        // triangle. Minimise sampled 3D error over BOTH incident triangles,
        // using the surface, not the UV length or the order of the node ids.
        double best = RealLast();
        for (int j = 2; j <= 6; ++j) {
          const auto t = uvAt(j / 8.);
          const auto point = surface->Value(t.X(), t.Y());
          double cost = 0.;
          for (int other : {a, b, e.opposite[0], e.opposite[1]}) {
            const gp_Pnt2d q((t.XY() + mesh->UVNode(other).XY()) * .5);
            const gp_Pnt chord((point.XYZ() + mesh->Node(other).XYZ()) * .5);
            cost = std::max(cost,
                            chord.SquareDistance(surface->Value(q.X(), q.Y())));
          }
          if (cost < best) {
            best = cost;
            uv = t;
            exact = point;
          }
        }
      }
      if (mesh->NbTriangles() + 2 * (added.size() + 1) > cap)
        return mesh;
      added.emplace_back(uv, exact);
      e.split = mesh->NbNodes() + int(added.size());
    }
    if (added.empty())
      break;
    Triangulation trial = new Poly_Triangulation(
        mesh->NbNodes() + int(added.size()),
        mesh->NbTriangles() + 2 * int(added.size()), true);
    for (int i = 1; i <= mesh->NbNodes(); ++i) {
      trial->SetNode(i, mesh->Node(i));
      trial->SetUVNode(i, mesh->UVNode(i));
    }
    int node = mesh->NbNodes(), count = 0;
    for (auto &[uv, xyz] : added) {
      trial->SetNode(++node, xyz);
      trial->SetUVNode(node, uv);
    }
    const auto normal = [&](int a, int b, int c) {
      return gp_Vec(trial->Node(a), trial->Node(b))
          .Crossed(gp_Vec(trial->Node(a), trial->Node(c)));
    };
    for (int i = 1; i <= mesh->NbTriangles(); ++i) {
      int p[3], m[3], splits = 0;
      mesh->Triangle(i).Get(p[0], p[1], p[2]);
      for (int j = 0; j < 3; ++j) {
        m[j] = edges.at(key(p[j], p[(j + 1) % 3])).split;
        if (m[j])
          ++splits;
      }
      if (!splits) {
        trial->SetTriangle(++count, mesh->Triangle(i));
        continue;
      }
      const auto parent = normal(p[0], p[1], p[2]);
      const auto emit = [&](int a, int b, int c) {
        const auto child = normal(a, b, c);
        if (!(parent.Dot(child) > 0.) ||
            !std::isfinite(child.SquareMagnitude()) ||
            !(child.SquareMagnitude() > 0.))
          return false;
        auto winding = [&](int x, int y, int z) {
          const auto origin = trial->UVNode(x).XY();
          return (trial->UVNode(y).XY() - origin)
              .Crossed(trial->UVNode(z).XY() - origin);
        };
        if (!(winding(p[0], p[1], p[2]) * winding(a, b, c) > 0))
          return false;
        trial->SetTriangle(++count, Poly_Triangle(a, b, c));
        return true;
      };
      if (splits == 3) {
        for (int j = 0; j < 3; ++j)
          if (!emit(p[j], m[j], m[(j + 2) % 3]))
            return mesh;
        if (!emit(m[0], m[1], m[2]))
          return mesh;
      } else {
        int j = 0;
        while (!m[j] || m[(j + 2) % 3])
          ++j;
        int a = p[j], b = p[(j + 1) % 3], c = p[(j + 2) % 3], ab = m[j],
            bc = m[(j + 1) % 3];
        if (!emit(a, ab, c))
          return mesh;
        if (bc) {
          if (!emit(ab, b, bc) || !emit(ab, bc, c))
            return mesh;
        } else if (!emit(ab, b, c))
          return mesh;
      }
    }
    if (count != trial->NbTriangles())
      break;
    // Re-evaluate using the same native estimator on a detached face. No
    // cached estimate or unmeasured triangle can promote a candidate.
    TopoDS_Face probe;
    BRep_Builder builder;
    builder.MakeFace(probe, surface, BRep_Tool::Tolerance(face));
    builder.UpdateFace(probe, trial);
    probe.Location(loc);
    BRepLib::UpdateDeflection(probe);
    Evidence next;
    if (!(trial->Deflection() >= 0 &&
          trial->Deflection() < mesh->Deflection()) ||
        !analyze(face, loc, trial, next) ||
        next.parametric >= proof.parametric || next.spatial > proof.spatial ||
        next.residual > std::max(Precision::Confusion(), proof.residual))
      continue;
    const auto after = fallbackCount(face, loc, trial);
    if (after < 0 || after > fallbackCount(face, loc, original))
      continue;
    next.added = trial->NbTriangles() - original->NbTriangles();
    next.before = proof.before;
    next.rounds = depth + 1;
    next.kind = proof.kind;
    proof = next;
    mesh = trial;
  }
  return mesh;
}
} // namespace
