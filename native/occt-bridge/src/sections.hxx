// Exact planar loop classification, section construction, and surface queries.
static TopoDS_Face sectionFace(const TopoDS_Shape &shape) {
  check(shape.ShapeType() == TopAbs_FACE &&
            BRepAdaptor_Surface(TopoDS::Face(shape)).GetType() == GeomAbs_Plane,
        "feature: expected a planar section");
  return TopoDS::Face(shape);
}

// Disjoint boundaries imply every vertex of one loop has the same
// classification against the other. Never use centroids for concave loops.
static Data nesting(const std::vector<TopoDS_Face> &faces, const Policy &p) {
  const auto n = faces.size();
  check(n && n <= 64, "feature: expected 1..64 contours");
  std::vector<TopoDS_Wire> wires;
  std::vector<gp_Pnt> samples;
  const auto plane = BRepAdaptor_Surface(faces.front()).Plane();
  for (const auto &face : faces) {
    const auto geom = BRepAdaptor_Surface(face).Plane();
    check(plane.Axis().Direction().IsParallel(geom.Axis().Direction(),
                                              p.direction) &&
              plane.Contains(geom.Location(), p.fuzzy) &&
              indexOf(face, TopAbs_WIRE).Extent() == 1,
          "feature: expected simple coplanar loops");
    wires.push_back(BRepTools::OuterWire(face));
    TopExp_Explorer it(wires.back(), TopAbs_VERTEX);
    check(it.More(), "feature: empty loop");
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
          throw std::runtime_error("feature: contours " + std::to_string(i) +
                                   " and " + std::to_string(j) +
                                   " intersect, touch or lack clearance");
      }
      BRepClass_FaceClassifier classify(faces[j], samples[i], p.fuzzy);
      auto state = classify.State();
      check(state == TopAbs_IN || state == TopAbs_OUT,
            "feature: uncertain contour classification");
      if (state == TopAbs_IN)
        containers[i].push_back(j);
    }
  }
  Data data;
  for (auto &parents : containers) {
    double parent = -1;
    for (auto j : parents) {
      check(containers[j].size() < parents.size(),
            "feature: cyclic contour nesting");
      if (containers[j].size() + 1 == parents.size()) {
        check(parent < 0, "feature: ambiguous contour parent");
        parent = double(j);
      }
    }
    check(parent >= 0 || parents.empty(), "feature: missing contour parent");
    data.insert(data.end(), {parent, double(parents.size())});
  }
  return data;
}

static TopoDS_Face perforate(const std::vector<TopoDS_Face> &faces,
                             const Policy &p) {
  check(faces.size() >= 2 && faces.size() <= 64,
        "feature: expected outer loop and holes");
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
        "feature: invalid perforated section");
  GProp_GProps prop;
  BRepGProp::SurfaceProperties(result(1), prop, p.integration, false);
  check(expected > p.area &&
            std::abs(prop.Mass() - expected) <= p.area + p.relative * expected,
        "measurement: perforated section area mismatch");
  return TopoDS::Face(result(1));
}

static TopoDS_Shape loftSolid(const std::vector<TopoDS_Face> &faces, bool ruled,
                              const Policy &p) {
  check(faces.size() >= 2 && faces.size() <= 32,
        "feature: loft needs 2..32 sections");
  BRepOffsetAPI_ThruSections loft(true, ruled, p.fuzzy);
  loft.SetMutableInput(false);
  loft.CheckCompatibility(true);
  for (size_t i = 0; i < faces.size(); ++i) {
    check(indexOf(faces[i], TopAbs_WIRE).Extent() == 1,
          "feature: loft requires a single wire per section");
    if (i) {
      BRepExtrema_DistShapeShape gap(faces[i - 1], faces[i]);
      check(gap.IsDone() && gap.Value() > p.length,
            "feature: adjacent loft sections intersect or coincide");
    }
    loft.AddWire(BRepTools::OuterWire(faces[i]));
  }
  loft.Build();
  check(loft.IsDone(), "feature: loft failed");
  return loft.Shape();
}

// Input: optional local X (zero = deterministic default), start, line/arc
// segments. Construct an open spine: never apply legacy profile auto-closing.
static TopoDS_Shape sweepSolid(const TopoDS_Face &profile, const Data &args,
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
    check(last.Distance(next) > p.length, "feature: zero length path segment");
    if (arc) {
      auto end = point(i);
      i += 3;
      check(next.Distance(end) > p.length && last.Distance(end) > p.length,
            "feature: coincident path arc points");
      GC_MakeArcOfCircle curve(last, next, end);
      check(curve.IsDone(), "feature: invalid path arc");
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
      throw std::runtime_error("feature: path is not tangent at segment " +
                               std::to_string(count + 1));
    curve.D1(curve.LastParameter(), pos, tangent);
    previous = gp_Dir(tangent);
    spine.Add(edge);
    check(spine.IsDone(), "feature: disconnected path");
    ++count;
    last = next;
  }
  check(count > 0 && count <= 128 && start.Distance(last) > p.length,
        "feature: expected an open path of 1..128 segments");
  auto wire = spine.Wire();
  check(indexOf(wire, TopAbs_VERTEX).Extent() == count + 1,
        "feature: repeated path vertices");
  auto plane = BRepAdaptor_Surface(profile).Plane();
  check(plane.Axis().Direction().IsParallel(gp::DZ(), p.direction) &&
            plane.Contains(gp::Origin(), p.fuzzy),
        "feature: sweep profile must use local XY");
  gp_Vec x(args[0], args[1], args[2]);
  if (x.SquareMagnitude() == 0)
    x = std::abs(first.X()) < 0.99 ? gp_Vec(gp::DX()) : gp_Vec(gp::DY());
  check(!first.IsParallel(gp_Dir(x), p.direction),
        "feature: sweep xdir parallel to tangent");
  gp_Trsf frame;
  frame.SetDisplacement(gp_Ax3(), gp_Ax3(start, first, gp_Dir(x)));
  auto section = BRepBuilderAPI_Transform(profile, frame, true).Shape();
  BRepOffsetAPI_MakePipe sweep(wire, section);
  check(sweep.IsDone(), "feature: sweep failed");
  return sweep.Shape();
}

static Data faceInfo(const TopoDS_Shape &s, const Policy &p) {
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
      dir = surf.Plane().Axis().Direction();
      // A reflected plane may have a left-handed parametric basis.
      if ((!surf.Plane().Direct()) != (face.Orientation() == TopAbs_REVERSED))
        dir.Reverse();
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
