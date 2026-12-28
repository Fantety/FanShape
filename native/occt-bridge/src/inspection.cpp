#include <chrono>
#include <future>
#include <OSD_Parallel.hxx>
#include <OSD_ThreadPool.hxx>
#include <Standard_Failure.hxx>
#include <cstring>
#include "internal.hxx"
#include <BOPAlgo_ArgumentAnalyzer.hxx>
#include <BOPAlgo_CheckerSI.hxx>
#include <BOPDS_DS.hxx>
#include <BOPDS_Pair.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepTools.hxx>
#include <GProp_GProps.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>

static Bnd_Box bounds(const TopoDS_Shape &s, const Policy &policy) {
  Bnd_Box b;
  BRepBndLib::AddOptimal(s, b, false, false);
  bool trimmed = false;
  for (TopExp_Explorer it(s, TopAbs_FACE); it.More(); it.Next()) {
    auto type = BRepAdaptor_Surface(TopoDS::Face(it.Current())).GetType();
    if (type != GeomAbs_Plane && type != GeomAbs_Cylinder &&
        type != GeomAbs_Cone)
      trimmed = true;
  }
  // Every generator of a bounded plane, cone or cylinder reaches a
  // trimming edge. For doubly curved faces verify unsupported extrema
  // against external finite planes covering the entire projected body.
  Bnd_Box boundary;
  for (TopExp_Explorer it(s, TopAbs_EDGE); it.More(); it.Next())
    BRepBndLib::AddOptimal(it.Current(), boundary, false, false);
  check(!boundary.IsVoid(), Status::Measurement, "no support edges");
  if (!trimmed)
    return boundary;
  gp_Pnt lo = b.CornerMin(), hi = b.CornerMax();
  double span = hi.Distance(lo);
  gp_Pnt center((lo.XYZ() + hi.XYZ()) * 0.5);
  for (int i = 1; i <= 3; ++i) {
    gp_Vec axis;
    axis.SetCoord(i, 1.);
    for (int sign : {-1, 1}) {
      double candidate = (sign < 0 ? lo : hi).Coord(i);
      double witness =
          (sign < 0 ? boundary.CornerMin() : boundary.CornerMax()).Coord(i);
      if (std::abs(candidate - witness) <= policy.length)
        continue;
      auto planeSupport = [&](double distance) {
        const auto offset = center.Translated(axis * (distance * sign));
        const auto plane = BRepBuilderAPI_MakeFace(gp_Pln(offset, gp_Dir(axis)),
                                                   -distance, distance,
                                                   -distance, distance).Face();
        BRepExtrema_DistShapeShape d(s, plane);
        check(d.IsDone() && d.NbSolution() > 0, Status::Measurement,
              "support plane distance failed");
        const double value = offset.Coord(i) - sign * d.Value();
        check(std::isfinite(value), Status::Measurement, "nonfinite support");
        // Extrema can report multiple near-minima in any order. Check all
        // returned points if we need evidence outside the optimal bound.
        for (int j = 1; j <= d.NbSolution(); ++j)
          if (std::abs(value - d.PointOnShape1(j).Coord(i)) <= policy.length)
            return std::make_pair(value, true);
        return std::make_pair(value, false);
      };
      const auto [support, witnessed] = planeSupport(span);
      if (sign * (candidate - support) < -policy.length) {
        // AddOptimal can undershoot an interior B-spline extremum on smooth
        // lofts. Require a conservative non-mesh enclosure AND a coincident
        // witness from a second, more distant plane before accepting it.
        Bnd_Box envelope;
        BRepBndLib::Add(s, envelope, false);
        const auto low = envelope.CornerMin(), high = envelope.CornerMax();
        candidate = (sign < 0 ? low : high).Coord(i);
        const double reach = 2. * std::max(span, low.Distance(high));
        const auto [second, confirmed] = planeSupport(reach);
        check(witnessed && confirmed &&
                  std::abs(second - support) <= policy.length,
              Status::Measurement, "inconsistent support plane witnesses");
      }
      check(sign * (support - witness) >= -policy.length &&
                sign * (candidate - support) >= -policy.length,
            Status::Measurement, "inconsistent support extremum");
      (sign < 0 ? lo : hi).SetCoord(i, support);
    }
  }
  Bnd_Box exact;
  exact.Add(lo);
  exact.Add(hi);
  return exact;
}
#include "measure.hxx"
void validateTopology(const TopoDS_Shape &s, int unique) {
  int count = 0;
  for (TopExp_Explorer it(s, TopAbs_SOLID); it.More(); it.Next())
    ++count;
  check(count == unique, Status::Topology, "repeated solid reference");
  for (auto type :
       {TopAbs_SHELL, TopAbs_FACE, TopAbs_WIRE, TopAbs_EDGE, TopAbs_VERTEX})
    check(!TopExp_Explorer(s, type, TopAbs_SOLID).More(), Status::Topology,
          "stray topology outside solid");
  auto edges = indexOf(s, TopAbs_EDGE);
  std::vector<int> uses(edges.Extent() + 1);
  for (TopExp_Explorer it(s, TopAbs_EDGE); it.More(); it.Next())
    ++uses[edges.FindIndex(it.Current())];
  for (int i = 1; i <= edges.Extent(); ++i)
    check(uses[i] == 2 || BRep_Tool::Degenerated(TopoDS::Edge(edges(i))),
          Status::Topology, "non-manifold edge");
}
Data exactBounds(const TopoDS_Shape &s, const Policy &policy) {
  double x, y, z, u, v, w;
  bounds(s, policy).Get(x, y, z, u, v, w);
  return {x,y,z,u,v,w};
}
// Scheduling hints must not mask a malformed face's own BRepCheck result.
// In particular, never construct a surface adaptor on a null surface.
bool checkComplexity(const TopoDS_Shape &s, bool &spline, int &faces) {
  spline = false;
  faces = 0;
  try {
    for (TopExp_Explorer it(s, TopAbs_FACE); it.More() && faces < 48; it.Next()) {
      const auto &face = TopoDS::Face(it.Current());
      if (!BRep_Tool::IsGeometric(face))
        return false;
      ++faces;
      if (BRepAdaptor_Surface(face).GetType() == GeomAbs_BSplineSurface) {
        spline = true;
        break;
      }
    }
    return true;
  } catch (const Standard_Failure &) {
    return false;
  }
}

Data summary(const TopoDS_Shape &s, bool deep, const Policy &policy, bool detailed, bool profile,
             Data *timings, int threads) {
  using Clock=std::chrono::steady_clock;
  auto start=profile ? Clock::now() : Clock::time_point{};
  Data phases;
  // A phase ends on both success and stack unwinding. The checked-row ABI
  // returns diagnostics independently of the ordinary summary payload.
  size_t phase = 0;
  struct PhaseTrace {
    Data *out;
    size_t &phase;
    Clock::time_point &start;
    void finish() const {
      if (out && phase < 7) {
        const auto now = Clock::now();
        (*out)[phase++] = std::chrono::duration<double, std::milli>(now - start).count();
        start = now;
      }
    }
    ~PhaseTrace() { finish(); }
  } trace{timings, phase, start};
  auto mark = [&] {
    if (timings) {
      trace.finish();
      return;
    }
    if (profile) {
      auto now=Clock::now();
      phases.push_back(std::chrono::duration<double,std::milli>(now-start).count());
      start=now;
    }
  };
  auto solids = indexOf(s, TopAbs_SOLID);
  if (timings)
    trace.finish();
  check(solids.Extent() > 0, Status::Topology, "no solid");
  validateTopology(s, solids.Extent());
  if (timings)
    trace.finish();
  for (TopExp_Explorer it(s, TopAbs_SHELL); it.More(); it.Next())
    check(BRep_Tool::IsClosed(it.Current()), Status::Topology, "open shell");
  if (timings)
    trace.finish();
  bool parallel = false;
  bool curved = false;
  // Large multi-solid reads have their own aggregate gate, before the
  // per-definition deep checks. Keep that gate on the original whole shape.
  const bool aggregate = !deep && solids.Extent() >= 32 && threads > 1;
  if (deep || aggregate) {
    int count = 0;
    if (checkComplexity(s, curved, count) && threads > 1 && (count >= 48 || curved) &&
        OSD_Parallel::ToUseOcctThreads()) {
      const auto pool = OSD_ThreadPool::DefaultPool(threads);
      parallel = pool->NbDefaultThreadsToLaunch() <= threads;
    }
  }
  if (timings)
    (*timings)[7] = parallel ? 1. : 0.;
  check(BRepCheck_Analyzer(s, true, parallel).IsValid(), "B-Rep validation failed");
  mark();
  if (deep) {
    BOPAlgo_ArgumentAnalyzer analyzer;
    analyzer.SetShape1(s);
    analyzer.SelfInterMode() = true;
    analyzer.SetRunParallel(parallel);
    // Negative shortcut only: a source vertex/vertex interference survives
    // CheckerSI::PostTreat unconditionally. This is the same OCCT check, not
    // an approximate proximity test. No pass, new vertex or checker error
    // can suppress the full analyzer below.
    if (curved) {
      bool witnessed = false;
      try {
        BOPAlgo_CheckerSI vv;
        vv.AddArgument(s);
        vv.SetNonDestructive(true);
        vv.SetFuzzyValue(analyzer.FuzzyValue());
        vv.SetLevelOfCheck(0);
        vv.Perform();
        if (!vv.HasErrors() && vv.PDS() != nullptr) {
          const auto &ds = *vv.PDS();
          for (const auto &pair : ds.Interferences()) {
            int a, b;
            pair.Indices(a, b);
            if (a != b && !ds.IsNewShape(a) && !ds.IsNewShape(b) &&
                ds.Shape(a).ShapeType() == TopAbs_VERTEX &&
                ds.Shape(b).ShapeType() == TopAbs_VERTEX) {
              witnessed = true;
              break;
            }
          }
        }
      } catch (const Standard_Failure &) { /* Full analyzer is authoritative. */
      }
      if (witnessed) {
        if (timings) {
          ++(*timings)[8];
          (*timings)[17] += 2;
          ++(*timings)[19];
        }
        throw BridgeError(Status::Topology, "deep check failed: self-intersection or faulty shape");
      }
    }
    analyzer.Perform();
    if (timings) {
      for (const auto &result : analyzer.GetCheckResult()) {
        if (result.GetCheckStatus() == BOPAlgo_SelfIntersect) {
          ++(*timings)[8];
          for (const auto &fault : result.GetFaultyShapes1())
            ++(*timings)[10 + int(fault.ShapeType())];
        } else
          ++(*timings)[9];
      }
    }
    check(!analyzer.HasFaulty() && !analyzer.HasErrors(), Status::Topology,
          "deep check failed: self-intersection or faulty shape");
  }
  mark();
  double x, y, z, u, w, h;
  bounds(s, policy).Get(x, y, z, u, w, h);
  mark();
  double boxVolume = (u - x) * (w - y) * (h - z);
  gp_Pnt ref((x + u) * 0.5, (y + w) * 0.5, (z + h) * 0.5);
  GProp_GProps v, a;
  // Validation has joined. Overlap the two read-only whole-shape traversals,
  // not partial sums: each retains its own accumulator, order and tolerance.
  // Retrieve the area second so a volume error still takes precedence.
  auto surfaceArea = [&] { return BRepGProp::SurfaceProperties(s, a, policy.integration, false); };
  std::future<double> area;
  if (aggregate && parallel)
    area = std::async(std::launch::async | std::launch::deferred, surfaceArea);
  double ev = BRepGProp::VolumeProperties(s, v, policy.integration, true, false);
  double ea = area.valid() ? area.get() : surfaceArea();
  Mass mass{v.Mass(), a.Mass(), v.CentreOfMass()};
  bool refine =
      mass.volume < boxVolume * 0.05 || !std::isfinite(mass.volume) ||
      !(ev >= 0 && ea >= 0 && ev <= policy.relative && ea <= policy.relative);
  for (TopExp_Explorer it(s, TopAbs_FACE); it.More() && !refine; it.Next()) {
    auto type = BRepAdaptor_Surface(TopoDS::Face(it.Current())).GetType();
    refine = type != GeomAbs_Plane && type != GeomAbs_Cylinder &&
             type != GeomAbs_Cone;
  }
  unsigned order = 0;
  if (refine) {
    auto last = integrate(s, ref, 12);
    for (int n : {20, 32, 48}) {
      mass = integrate(s, ref, n);
      ev = std::abs(mass.volume - last.volume);
      ea = std::abs(mass.area - last.area);
      if (ev <= policy.volume + policy.relative * mass.volume * 0.1 &&
          ea <= policy.area + policy.relative * mass.area * 0.1 &&
          mass.center.Distance(last.center) <=
              policy.length + policy.relative * ref.Distance(gp_Pnt(x, y, z))) {
        order = n;
        break;
      }
      last = mass;
    }
    check(order != 0, Status::Measurement,
          "area, volume or centroid did not converge");
  } else {
    ev *= mass.volume;
    ea *= mass.area;
  }
  check(mass.volume > 0 && mass.area > 0 &&
            mass.volume <= boxVolume * (1. + policy.relative) + policy.volume,
        Status::Measurement, "invalid mass properties");
  auto c = mass.center;
  Data result{double(solids.Extent()),
              mass.volume,
              mass.area,
              x,
              y,
              z,
              u,
              w,
              h,
              c.X(),
              c.Y(),
              c.Z(),
              double(indexOf(s, TopAbs_FACE).Extent()),
              double(indexOf(s, TopAbs_EDGE).Extent())};
  if (detailed)
    result.insert(result.end(), {ev, ea, double(order)});
  mark();
  result.insert(result.end(),phases.begin(),phases.end());
  return result;
}
// Each row is [status, trace length, trace..., summary OR error bytes].
// In particular a faulty object is never run again just to obtain its error.
Data checkRow(const TopoDS_Shape &s, const Policy &policy, bool deep, bool profile, int threads) {
  Data trace(profile ? 20 : 0), payload;
  unsigned status = 0;
  auto failure = [&](unsigned kind, const char *message) {
    status = kind;
    if (!message)
      message = "unknown OCCT failure";
    const auto *bytes = reinterpret_cast<const unsigned char *>(message);
    payload.assign(bytes, bytes + std::min<size_t>(1023, std::strlen(message)));
  };
  try {
    payload = summary(s, deep, policy, true, profile, profile ? &trace : nullptr, threads);
  } catch (const BridgeError &e) {
    failure(unsigned(e.status), e.what());
  } catch (const Standard_Failure &e) {
    failure(7, e.GetMessageString());
  } catch (const std::exception &e) {
    failure(7, e.what());
  }
  Data row{double(status), double(trace.size())};
  row.insert(row.end(), trace.begin(), trace.end());
  row.insert(row.end(), payload.begin(), payload.end());
  return row;
}
Data edges(const Shape &shape, const Policy &policy) {
  Data d;
  auto &s = shape.body;
  auto list = indexOf(s, TopAbs_EDGE);
  auto faces = indexOf(s, TopAbs_FACE);
  std::vector<unsigned> edgeTags(list.Extent() + 1, 0);
  for (const auto &entry : shape.tags) {
    const int i = list.FindIndex(entry.first);
    if (i) edgeTags[i] = entry.second;
  }
  std::vector<std::set<int>> rims(faces.Extent() + 1);
  std::vector<bool> indexed(faces.Extent() + 1);
  std::vector<std::vector<int>> adjacent(list.Extent() + 1);
  for (int j = 1; j <= faces.Extent(); ++j) {
    auto perimeter = indexOf(faces(j), TopAbs_EDGE);
    for (int k = 1; k <= perimeter.Extent(); ++k)
      adjacent[list.FindIndex(perimeter(k))].push_back(j);
  }
  auto box = bounds(s, policy);
  for (int i = 1; i <= list.Extent(); ++i) {
    auto e = TopoDS::Edge(list(i));
    if (BRep_Tool::Degenerated(e))
      continue;
    BRepAdaptor_Curve curve(e);
    GProp_GProps props;
    BRepGProp::LinearProperties(e, props);
    auto center = props.CentreOfMass();
    double kind = 0, r = 0;
    gp_Vec axis;
    if (curve.GetType() == GeomAbs_Line) {
      kind = 1;
      axis = curve.Line().Direction();
    }
    if (curve.GetType() == GeomAbs_Circle) {
      kind = 2;
      axis = curve.Circle().Axis().Direction();
      r = curve.Circle().Radius();
      center = curve.Circle().Location();
    }
    int rim = 0, adj = 0;
    gp_Vec normal;
    bool seam = false;
    const unsigned tag = edgeTags[i];
    for (int j : adjacent[i]) {
      auto f = TopoDS::Face(faces(j));
      if (BRep_Tool::IsClosed(e, f))
        seam = true;
      BRepAdaptor_Surface surf(f);
      if (surf.GetType() == GeomAbs_Cylinder)
        adj |= 2;
      if (surf.GetType() != GeomAbs_Plane)
        continue;
      adj |= 1;
      gp_Vec dir(surf.Plane().Axis().Direction());
      if (f.Orientation() == TopAbs_REVERSED)
        dir.Reverse();
      // Two planar neighbours can have different normals. Retain both for
      // selectors.
      for (int k = 0; k < 3; ++k)
        if (std::abs(dir.Coord(k + 1)) >
            1. - 0.5 * policy.direction * policy.direction)
          adj |= 4 << k;
      if (std::abs(dir.Z()) > 1. - 0.5 * policy.direction * policy.direction) {
        if (!indexed[j]) {
          const auto wire = indexOf(BRepTools::OuterWire(f), TopAbs_EDGE);
          for (int k = 1; k <= wire.Extent(); ++k)
            rims[j].insert(list.FindIndex(wire(k)));
          indexed[j] = true;
        }
        const bool outer = rims[j].count(i) != 0;
        double z = surf.Plane().Location().Z();
        if (std::abs(z - box.CornerMax().Z()) < policy.length)
          rim = outer ? 1 : 2;
        if (std::abs(z - box.CornerMin().Z()) < policy.length)
          rim = outer ? -1 : -2;
        normal = dir;
      } else if (normal.SquareMagnitude() == 0)
        normal = dir;
    }
    if (seam)
      continue;
    d.insert(d.end(),
             {double(i), kind, props.Mass(), r, axis.X(), axis.Y(), axis.Z(),
              center.X(), center.Y(), center.Z(), double(rim), double(adj),
              normal.X(), normal.Y(), normal.Z(), double(tag)});
  }
  return d;
}
Data faceInfo(const TopoDS_Shape &s, const Policy &p) {
  const auto faces = indexOf(s, TopAbs_FACE);
  Data out;
  for (int i = 1; i <= faces.Extent(); ++i) {
    const auto face = TopoDS::Face(faces(i));
    BRepAdaptor_Surface surf(face);
    GProp_GProps mass;
    BRepGProp::SurfaceProperties(face, mass, p.integration, false);
    const auto c = mass.CentreOfMass();
    gp_Vec dir(0, 0, 0);
    double kind = 0, r = 0;
    switch (surf.GetType()) {
    case GeomAbs_Plane:
      kind = 1;
      dir = outwardNormal(face, surf.Plane());
      break;
    case GeomAbs_Cylinder:
      kind = 2;
      dir = surf.Cylinder().Axis().Direction();
      r = surf.Cylinder().Radius();
      break;
    case GeomAbs_Cone:
      kind = 3;
      dir = surf.Cone().Axis().Direction();
      break;
    case GeomAbs_Sphere:
      kind = 4;
      r = surf.Sphere().Radius();
      break;
    case GeomAbs_Torus:
      kind = 5;
      dir = surf.Torus().Axis().Direction();
      r = surf.Torus().MajorRadius();
      break;
    default:
      break;
    }
    out.insert(out.end(), {double(i), kind, mass.Mass(), c.X(), c.Y(), c.Z(),
                           dir.X(), dir.Y(), dir.Z(), r,
                           double(indexOf(face, TopAbs_WIRE).Extent())});
  }
  return out;
}
