#include "internal.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepOffsetAPI_MakePipe.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <TopoDS_Compound.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <GProp_GProps.hxx>
#include <NCollection_List.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax3.hxx>

// Exact planar loop classification, section construction, and surface queries.
TopoDS_Face sectionFace(const TopoDS_Shape &shape) {
  check(shape.ShapeType() == TopAbs_FACE &&
            BRepAdaptor_Surface(TopoDS::Face(shape)).GetType() == GeomAbs_Plane,
        Status::Feature, "expected a planar section");
  return TopoDS::Face(shape);
}

// Disjoint boundaries imply every vertex of one loop has the same
// classification against the other. Never use centroids for concave loops.
Data nesting(const std::vector<TopoDS_Face> &faces, const Policy &p) {
  const auto n = faces.size();
  check(n && n <= 64, Status::Feature, "expected 1..64 contours");
  std::vector<TopoDS_Wire> wires;
  std::vector<gp_Pnt> samples;
  const auto plane = BRepAdaptor_Surface(faces.front()).Plane();
  for (const auto &face : faces) {
    const auto geom = BRepAdaptor_Surface(face).Plane();
    check(plane.Axis().Direction().IsParallel(geom.Axis().Direction(),
                                              p.direction) &&
              plane.Contains(geom.Location(), p.fuzzy) &&
              indexOf(face, TopAbs_WIRE).Extent() == 1,
          Status::Feature, "expected simple coplanar loops");
    wires.push_back(BRepTools::OuterWire(face));
    TopExp_Explorer it(wires.back(), TopAbs_VERTEX);
    check(it.More(), Status::Feature, "empty loop");
    samples.push_back(BRep_Tool::Pnt(TopoDS::Vertex(it.Current())));
  }
  std::vector<std::vector<size_t>> containers(n);
  for (size_t i = 0; i < n; ++i) {
    for (size_t j = 0; j < n; ++j) {
      if (i == j)
        continue;
      if (j > i) {
        BRepExtrema_DistShapeShape gap(wires[i], wires[j]);
        if (!gap.IsDone() || gap.Value() <= p.length)
          throw BridgeError(Status::Feature,
                            "contours " + std::to_string(i) + " and " +
                                std::to_string(j) +
                                " intersect, touch or lack clearance");
      }
      BRepClass_FaceClassifier classify(faces[j], samples[i], p.fuzzy);
      auto state = classify.State();
      check(state == TopAbs_IN || state == TopAbs_OUT, Status::Feature,
            "uncertain contour classification");
      if (state == TopAbs_IN)
        containers[i].push_back(j);
    }
  }
  Data data;
  for (auto &parents : containers) {
    double parent = -1;
    for (auto j : parents) {
      check(containers[j].size() < parents.size(), Status::Feature,
            "cyclic contour nesting");
      if (containers[j].size() + 1 == parents.size()) {
        check(parent < 0, Status::Feature, "ambiguous contour parent");
        parent = double(j);
      }
    }
    check(parent >= 0 || parents.empty(), Status::Feature,
          "missing contour parent");
    data.insert(data.end(), {parent, double(parents.size())});
  }
  return data;
}

TopoDS_Face perforate(const std::vector<TopoDS_Face> &faces, const Policy &p) {
  check(faces.size() >= 2 && faces.size() <= 64, Status::Feature,
        "expected outer loop and holes");
  NCollection_List<TopoDS_Shape> stock, tools;
  stock.Append(faces.front());
  double expected = 0;
  for (size_t i = 0; i < faces.size(); ++i) {
    GProp_GProps prop;
    BRepGProp::SurfaceProperties(faces[i], prop, p.integration, false);
    expected += i == 0 ? prop.Mass() : -prop.Mass();
    if (i)
      tools.Append(faces[i]);
  }
  BRepAlgoAPI_Cut cut;
  cut.SetArguments(stock);
  cut.SetTools(tools);
  cut.SetNonDestructive(true);
  cut.SetFuzzyValue(p.fuzzy);
  cut.Build();
  requireBoolean(cut);
  const auto result = indexOf(cut.Shape(), TopAbs_FACE);
  check(result.Extent() == 1 &&
            indexOf(result(1), TopAbs_WIRE).Extent() == faces.size() &&
            BRepCheck_Analyzer(result(1)).IsValid(),
        Status::Feature, "invalid perforated section");
  GProp_GProps prop;
  BRepGProp::SurfaceProperties(result(1), prop, p.integration, false);
  check(expected > p.area &&
            std::abs(prop.Mass() - expected) <= p.area + p.relative * expected,
        Status::Measurement, "perforated section area mismatch");
  return TopoDS::Face(result(1));
}

struct LoftBoundary {
  TopoDS_Compound walls;
  TopoDS_Shape first, last;
};
static TopoDS_Shape makeLoft(const std::vector<TopoDS_Face> &faces, bool ruled,
                             const Policy &p, LoftBoundary *boundary) {
  check(faces.size() >= 2 && faces.size() <= 32, Status::Feature,
        "loft needs 2..32 sections");
  BRepOffsetAPI_ThruSections loft(true, ruled, p.fuzzy);
  loft.SetMutableInput(false);
  loft.CheckCompatibility(true);
  for (size_t i = 0; i < faces.size(); ++i) {
    check(indexOf(faces[i], TopAbs_WIRE).Extent() == 1, Status::Feature,
          "loft requires a single wire per section");
    if (i) {
      BRepExtrema_DistShapeShape gap(faces[i - 1], faces[i]);
      check(gap.IsDone() && gap.Value() > p.length, Status::Feature,
            "adjacent loft sections intersect or coincide");
    }
    loft.AddWire(BRepTools::OuterWire(faces[i]));
  }
  loft.Build();
  check(loft.IsDone(), Status::Feature, "loft failed");
  if (boundary) {
    auto &[walls, first, last] = *boundary;
    BRep_Builder builder;
    builder.MakeCompound(walls);
    first = loft.FirstShape();
    last = loft.LastShape();
    const auto all = indexOf(loft.Shape(), TopAbs_FACE);
    check(all.Contains(first) && all.Contains(last) && !first.IsSame(last),
          Status::Feature, "cannot identify loft end caps");
    for (int i = 1; i <= all.Extent(); ++i)
      if (!all(i).IsSame(first) && !all(i).IsSame(last))
        builder.Add(walls, all(i));
  }
  return loft.Shape();
}

TopoDS_Shape loftSolid(const std::vector<TopoDS_Face> &faces, bool ruled,
                       const Policy &p) {
  return makeLoft(faces, ruled, p, nullptr);
}

// The caller supplies the correspondence while sketch-local IDs still exist.
// Never infer it from the enumeration of wires after a boolean or transform.
TopoDS_Shape loftRegions(const std::vector<TopoDS_Face> &faces, bool ruled,
                         double loops, const Policy &p) {
  check(loops >= 2 && loops <= 64 && std::floor(loops) == loops &&
            faces.size() % size_t(loops) == 0 && faces.size() / loops >= 2 &&
            faces.size() / loops <= 32,
        Status::Feature, "invalid loft section matrix");
  const auto width = size_t(loops);
  auto track = [&](size_t j, LoftBoundary *boundary) {
    std::vector<TopoDS_Face> column;
    for (size_t i = j; i < faces.size(); i += width)
      column.push_back(faces[i]);
    return makeLoft(column, ruled, p, boundary);
  };
  auto volume = [&](const TopoDS_Shape &body) {
    const auto info = summary(body, true, p, true);
    check(info[0] == 1, Status::Topology, "loft requires one solid per track");
    return info[1];
  };
  LoftBoundary boundary;
  const auto body = track(0, &boundary);
  const double stockVolume = volume(body);
  double removed = 0;
  NCollection_List<TopoDS_Shape> stock, tools;
  stock.Append(body);
  for (size_t j = 1; j < width; ++j) {
    const auto hole = track(j, nullptr);
    removed += volume(hole);
    // End caps are deliberately coplanar. Check separation over the *whole*
    // transition, not just the sections, including tangent or crossing tracks.
    auto clear = [&](const TopoDS_Shape &other) {
      BRepExtrema_DistShapeShape gap(hole, other);
      return gap.IsDone() && gap.Value() > p.length;
    };
    if (!clear(boundary.walls))
      throw BridgeError(Status::Feature, "hole track " + std::to_string(j) +
                                             " touches the outer loft wall");
    size_t k = 0;
    for (const auto &other : tools) {
      ++k;
      if (!clear(other))
        throw BridgeError(Status::Feature, "hole tracks " + std::to_string(k) +
                                               " and " + std::to_string(j) +
                                               " touch or cross; check holes order");
    }
    tools.Append(hole);
  }
  BRepAlgoAPI_Cut cut;
  cut.SetArguments(stock);
  cut.SetTools(tools);
  cut.SetNonDestructive(true);
  cut.SetFuzzyValue(p.fuzzy);
  cut.Build();
  requireBoolean(cut);
  const auto result = cut.Shape();
  for (const auto &cap : {boundary.first, boundary.last}) {
    const auto &rim = cut.Modified(cap);
    check(rim.Extent() == 1 && rim.First().ShapeType() == TopAbs_FACE &&
              indexOf(rim.First(), TopAbs_WIRE).Extent() == int(width),
          Status::Feature, "loft end cap is missing an opening");
  }
  const double actual = stockVolume - volume(result);
  check(actual > p.volume &&
            std::abs(removed - actual) <=
                p.volume + p.relative * removed + p.integration * stockVolume,
        Status::Measurement, "loft holes not contained; volume mismatch");
  return result;
}

// Input: optional local X (zero = deterministic default), start, line/arc
// segments. Construct an open spine: never apply legacy profile auto-closing.
TopoDS_Shape sweepSolid(const TopoDS_Face &profile, const Data &args,
                        const Policy &p) {
  auto point = [&](size_t k) {
    return gp_Pnt(args.at(k), args.at(k + 1), args.at(k + 2));
  };
  gp_Pnt start = point(3), last = start;
  gp_Dir first, previous;
  BRepBuilderAPI_MakeWire spine;
  int count = 0;
  for (size_t i = 6; i < args.size();) {
    bool arc = args.at(i++) != 0;
    auto next = point(i);
    i += 3;
    TopoDS_Edge edge;
    check(last.Distance(next) > p.length, Status::Feature,
          "zero length path segment");
    if (arc) {
      auto end = point(i);
      i += 3;
      check(next.Distance(end) > p.length && last.Distance(end) > p.length,
            Status::Feature, "coincident path arc points");
      GC_MakeArcOfCircle curve(last, next, end);
      check(curve.IsDone(), Status::Feature, "invalid path arc");
      edge = BRepBuilderAPI_MakeEdge(curve.Value()).Edge();
      next = end;
    } else {
      edge = BRepBuilderAPI_MakeEdge(last, next).Edge();
    }
    BRepAdaptor_Curve curve(edge);
    gp_Pnt pos;
    gp_Vec tangent;
    curve.D1(curve.FirstParameter(), pos, tangent);
    if (count == 0)
      first = gp_Dir(tangent);
    else if (!previous.IsEqual(gp_Dir(tangent), p.direction))
      throw BridgeError(Status::Feature, "path is not tangent at segment " +
                                             std::to_string(count + 1));
    curve.D1(curve.LastParameter(), pos, tangent);
    previous = gp_Dir(tangent);
    spine.Add(edge);
    check(spine.IsDone(), Status::Feature, "disconnected path");
    ++count;
    last = next;
  }
  check(count > 0 && count <= 128 && start.Distance(last) > p.length,
        Status::Feature, "expected an open path of 1..128 segments");
  auto wire = spine.Wire();
  check(indexOf(wire, TopAbs_VERTEX).Extent() == count + 1, Status::Feature,
        "repeated path vertices");
  auto plane = BRepAdaptor_Surface(profile).Plane();
  check(plane.Axis().Direction().IsParallel(gp::DZ(), p.direction) &&
            plane.Contains(gp::Origin(), p.fuzzy),
        Status::Feature, "sweep profile must use local XY");
  gp_Vec x(args[0], args[1], args[2]);
  if (x.SquareMagnitude() == 0)
    x = std::abs(first.X()) < 0.99 ? gp_Vec(gp::DX()) : gp_Vec(gp::DY());
  check(!first.IsParallel(gp_Dir(x), p.direction), Status::Feature,
        "sweep xdir parallel to tangent");
  gp_Trsf frame;
  frame.SetDisplacement(gp_Ax3(), gp_Ax3(start, first, gp_Dir(x)));
  auto section = BRepBuilderAPI_Transform(profile, frame, true).Shape();
  BRepOffsetAPI_MakePipe sweep(wire, section);
  check(sweep.IsDone(), Status::Feature, "sweep failed");
  return sweep.Shape();
}
