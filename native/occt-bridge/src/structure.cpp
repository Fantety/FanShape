#include "internal.hxx"
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepClass_Edge.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <Standard_Failure.hxx>
#include <gp_Lin.hxx>
#include <map>

// Compare the actual trimmed regions, not just their areas or volumes. The
// transformed operand is always a copy, even for orientation-preserving maps.
Data equivalent(const TopoDS_Shape &s, const Data &a, const Policy &tol) {
  check(a.size() >= 13 && a[12] >= 0 && a[12] <= a.size() - 13 &&
            a[12] == std::floor(a[12]),
        "invalid comparison");
  gp_Trsf tr;
  tr.SetValues(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9],
               a[10], a[11]);
  for (int i = 0; i < 3; ++i)
    for (int j = 0; j < 3; ++j)
      check(std::abs(tr.Value(i + 1, j + 1) - a[i * 4 + j]) <= tol.direction,
            "invalid isometry");
  check(std::abs(std::abs(tr.ScaleFactor()) - 1.) <= tol.direction,
        "invalid scale");
  TopoDS_Shape src = s, dst = s;
  const bool patch = a[12] > 0;
  if (patch) {
    auto faces = indexOf(s, TopAbs_FACE);
    auto select = [&](size_t begin, size_t end) {
      check(begin < end, "missing comparison faces");
      BRep_Builder b;
      TopoDS_Compound out;
      b.MakeCompound(out);
      for (size_t i = begin; i < end; ++i) {
        check(a[i] >= 1 && a[i] <= faces.Extent() && a[i] == std::floor(a[i]),
              "invalid comparison face");
        b.Add(out, faces(int(a[i])));
      }
      return out;
    };
    src = select(13, 13 + size_t(a[12]));
    dst = select(13 + size_t(a[12]), a.size());
  } else
    check(a.size() == 13, "missing comparison faces");
  BRepBuilderAPI_Transform transform(src, tr, true);
  const auto moved = transform.Shape();
  check(BRepCheck_Analyzer(moved).IsValid(), Status::Measurement,
        "invalid transformed geometry");
  auto remains = [&](const TopoDS_Shape &first, const TopoDS_Shape &second) {
    BRepAlgoAPI_Cut diff;
    NCollection_List<TopoDS_Shape> left, right;
    left.Append(first);
    right.Append(second);
    diff.SetArguments(left);
    diff.SetTools(right);
    diff.SetNonDestructive(true);
    diff.SetFuzzyValue(tol.fuzzy);
    diff.Build();
    requireBoolean(diff);
    check(!diff.Shape().IsNull() && BRepCheck_Analyzer(diff.Shape()).IsValid(),
          Status::Measurement, "uncertain geometry difference");
    return TopExp_Explorer(diff.Shape(), patch ? TopAbs_FACE : TopAbs_SOLID)
        .More();
  };
  const bool left = remains(moved, dst), right = remains(dst, moved);
  check(left == right, Status::Measurement,
        "inconsistent directed differences");
  return {left ? 0. : 1.};
}

namespace {
// A periodic seam is an implementation detail, not a physical edge. Its
// endpoints are still ambiguous: they may also lie on a trimming boundary.
bool interior(const TopoDS_Face &face, double u, double v, const Policy &tol) {
  BRepClass_FaceClassifier c(face, gp_Pnt2d(u, v), tol.length);
  if (c.State() == TopAbs_IN)
    return true;
  if (c.State() != TopAbs_ON || c.Position() != IntRes2d_Middle)
    return false;
  const auto &edge = c.Edge().Edge();
  return !edge.IsNull() && BRep_Tool::IsClosed(edge, face) &&
         !BRep_Tool::Degenerated(edge);
}
double fraction(int n, int base) {
  double result = 0., k = 1.;
  while (n) {
    k /= base;
    result += k * (n % base);
    n /= base;
  }
  return result;
}
} // namespace

// Each probe is [face, sample index (-1 for explicit), xyz]. Reuse the solid
// classifier and intersector across the batch, never across different shapes.
Data thickness(const TopoDS_Shape &s, const Data &a, const Policy &tol) {
  check(a.size() >= 6 && a.size() <= 1281 && a.size() % 5 == 1 && a[0] > 0,
        "invalid thickness probes");
  auto faces = indexOf(s, TopAbs_FACE);
  IntCurvesFace_ShapeIntersector ray;
  ray.Load(s, tol.fuzzy);
  BRepClass3d_SolidClassifier solid(s);
  std::map<int, int> sequence;
  Data data;
  for (size_t i = 1; i < a.size(); i += 5) {
    check(a[i] >= 1 && a[i] <= faces.Extent() && a[i] == std::floor(a[i]),
          "invalid probe face");
    const auto &f = TopoDS::Face(faces(int(a[i])));
    gp_Pnt p(a[i + 2], a[i + 3], a[i + 4]);
    gp_Vec normal;
    gp_Pnt exit;
    int exitFace = 0;
    double depth = 0.;
    auto probe = [&]() -> int {
      double u0, u1, v0, v1, u = 0., v = 0.;
      BRepTools::UVBounds(f, u0, u1, v0, v1);
      BRepAdaptor_Surface surf(f, false);
      auto inside = [&]() { return interior(f, u, v, tol); };
      if (a[i + 1] < 0.) {
        GeomAPI_ProjectPointOnSurf proj(p, BRep_Tool::Surface(f), u0, u1, v0,
                                        v1, tol.fuzzy);
        if (!proj.IsDone() || !proj.NbPoints() ||
            proj.LowerDistance() > tol.length)
          return 2;
        proj.LowerDistanceParameters(u, v);
        if (!inside())
          return 2;
      } else {
        int &n = sequence[int(a[i])];
        bool found = false;
        for (int trial = 0; trial < 96; ++trial) {
          ++n;
          u = u0 + (u1 - u0) * fraction(n, 2);
          v = v0 + (v1 - v0) * fraction(n, 3);
          if (inside()) {
            found = true;
            break;
          }
        }
        if (!found)
          return 1;
      }
      gp_Vec du, dv;
      surf.D1(u, v, p, du, dv);
      normal = du.Crossed(dv);
      if (normal.Magnitude() <= tol.fuzzy)
        return 3;
      normal.Normalize();
      if (f.Orientation() != TopAbs_REVERSED)
        normal.Reverse();
      gp_Lin line(p, gp_Dir(normal));
      ray.Perform(line, -tol.length, a[0]);
      if (!ray.IsDone())
        return 4;
      struct Hit {
        double t;
        int id;
        bool boundary;
      };
      std::vector<Hit> hits;
      bool start = false;
      for (int j = 1; j <= ray.NbPnt(); ++j) {
        const double t = ray.WParameter(j);
        const int id = faces.FindIndex(ray.Face(j));
        if (std::abs(t) <= tol.length) {
          if (id != int(a[i]))
            return 3;
          start = true;
        } else if (t > 0.) {
          const bool boundary =
              ray.State(j) != TopAbs_IN &&
              !interior(ray.Face(j), ray.UParameter(j), ray.VParameter(j), tol);
          hits.push_back({t, id, boundary});
        }
      }
      if (!start)
        return 3;
      std::sort(hits.begin(), hits.end(),
                [](Hit x, Hit y) { return x.t < y.t; });
      auto state = [&](double t) {
        solid.Perform(p.Translated(normal * t), tol.fuzzy);
        return solid.State();
      };
      double prev = 0.;
      for (size_t j = 0; j < hits.size();) {
        Hit h = hits[j++];
        while (j < hits.size() && hits[j].t - h.t <= tol.length) {
          // Two distinct faces separated by less than tolerance may bound a
          // real gap. Never merge such a gap into one material interval.
          if (hits[j].id != h.id || hits[j].t - h.t > tol.fuzzy)
            return 3;
          if (hits[j].boundary)
            h.boundary = true;
          ++j;
        }
        const double next = j < hits.size() ? hits[j].t : a[0];
        if (state((prev + h.t) * .5) != TopAbs_IN)
          return 3;
        const auto after = state((h.t + next) * .5);
        if (after == TopAbs_OUT) {
          if (h.boundary || !h.id)
            return 3;
          exitFace = h.id;
          depth = h.t;
          exit = p.Translated(normal * depth);
          return 0;
        }
        if (after != TopAbs_IN || h.boundary)
          return 3;
        prev = h.t; // tangent, not a gap in the material
      }
      return 4;
    };
    int code = 5;
    try {
      code = probe();
    } catch (const Standard_Failure &) {
    }
    data.insert(data.end(), {double(code), p.X(), p.Y(), p.Z(), normal.X(),
                             normal.Y(), normal.Z(), double(exitFace), exit.X(),
                             exit.Y(), exit.Z(), depth});
  }
  return data;
}
