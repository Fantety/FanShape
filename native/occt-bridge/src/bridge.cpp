#include "bridge.h"
#include <BOPAlgo_ArgumentAnalyzer.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass_FaceClassifier.hxx>
#include <BRepOffsetAPI_MakePipe.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <gp_Ax3.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepGProp.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCone.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRepPrimAPI_MakeSphere.hxx>
#include <BRepPrimAPI_MakeTorus.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <GProp_GProps.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <Standard_Version.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>
#include <algorithm>
#include <cmath>
#include <gp_Circ.hxx>
#include <gp_Pln.hxx>
#include <memory>
#include <set>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

static_assert(OCC_VERSION_MAJOR == 8 && OCC_VERSION_MINOR == 0 &&
                  OCC_VERSION_MAINTENANCE == 2,
              "OCCT 8.0.2 required");
static constexpr Policy defaults{1.e-6,  1.e-6,  1.e-6, 1.e-10,
                                 1.e-10, 1.e-10, 1.e-7};
using Tags = std::vector<std::pair<TopoDS_Shape, unsigned>>;
struct Shape {
  TopoDS_Shape body;
  Tags tags;
  std::set<unsigned> deleted;
  std::string warning;
};
using Data = std::vector<double>;
static void check(bool ok, const char *msg) {
  if (!ok)
    throw std::runtime_error(msg);
}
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
  check(!boundary.IsVoid(), "measurement: no support edges");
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
      auto offset = center.Translated(axis * (span * sign));
      auto plane = BRepBuilderAPI_MakeFace(gp_Pln(offset, gp_Dir(axis)), -span,
                                           span, -span, span)
                       .Face();
      BRepExtrema_DistShapeShape d(s, plane);
      check(d.IsDone(), "measurement: support plane distance failed");
      double support = offset.Coord(i) - sign * d.Value();
      check(std::isfinite(support) &&
                sign * (support - witness) >= -policy.length &&
                sign * (candidate - support) >= -policy.length,
            "measurement: inconsistent support extremum");
      (sign < 0 ? lo : hi).SetCoord(i, support);
    }
  }
  Bnd_Box exact;
  exact.Add(lo);
  exact.Add(hi);
  return exact;
}
static NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>
indexOf(const TopoDS_Shape &s, TopAbs_ShapeEnum kind) {
  NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> map;
  TopExp::MapShapes(s, kind, map);
  return map;
}
#include "measure.hxx"
static void validateTopology(const TopoDS_Shape &s, int unique) {
  int count = 0;
  for (TopExp_Explorer it(s, TopAbs_SOLID); it.More(); it.Next())
    ++count;
  check(count == unique, "topology: repeated solid reference");
  for (auto type :
       {TopAbs_SHELL, TopAbs_FACE, TopAbs_WIRE, TopAbs_EDGE, TopAbs_VERTEX})
    check(!TopExp_Explorer(s, type, TopAbs_SOLID).More(),
          "topology: stray topology outside solid");
  auto edges = indexOf(s, TopAbs_EDGE);
  std::vector<int> uses(edges.Extent() + 1);
  for (TopExp_Explorer it(s, TopAbs_EDGE); it.More(); it.Next())
    ++uses[edges.FindIndex(it.Current())];
  for (int i = 1; i <= edges.Extent(); ++i)
    check(uses[i] == 2 || BRep_Tool::Degenerated(TopoDS::Edge(edges(i))),
          "topology: non-manifold edge");
}
static Data summary(const TopoDS_Shape &s, bool deep, const Policy &policy,
                    bool detailed) {
  auto solids = indexOf(s, TopAbs_SOLID);
  check(solids.Extent() > 0, "topology: no solid");
  validateTopology(s, solids.Extent());
  for (TopExp_Explorer it(s, TopAbs_SHELL); it.More(); it.Next())
    check(BRep_Tool::IsClosed(it.Current()), "topology: open shell");
  check(BRepCheck_Analyzer(s).IsValid(), "B-Rep validation failed");
  if (deep) {
    BOPAlgo_ArgumentAnalyzer analyzer;
    analyzer.SetShape1(s);
    analyzer.SelfInterMode() = true;
    analyzer.Perform();
    check(!analyzer.HasFaulty() && !analyzer.HasErrors(),
          "topology: deep check failed: self-intersection or faulty shape");
  }
  double x, y, z, u, w, h;
  bounds(s, policy).Get(x, y, z, u, w, h);
  double boxVolume = (u - x) * (w - y) * (h - z);
  gp_Pnt ref((x + u) * 0.5, (y + w) * 0.5, (z + h) * 0.5);
  GProp_GProps v, a;
  double ev =
      BRepGProp::VolumeProperties(s, v, policy.integration, true, false);
  double ea = BRepGProp::SurfaceProperties(s, a, policy.integration, false);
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
    check(order != 0, "measurement: area, volume or centroid did not converge");
  } else {
    ev *= mass.volume;
    ea *= mass.area;
  }
  check(mass.volume > 0 && mass.area > 0 &&
            mass.volume <= boxVolume * (1. + policy.relative) + policy.volume,
        "measurement: invalid mass properties");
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
  return result;
}
static Data edges(const Shape &shape, const Policy &policy) {
  Data d;
  auto &s = shape.body;
  auto list = indexOf(s, TopAbs_EDGE);
  auto faces = indexOf(s, TopAbs_FACE);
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
    unsigned tag = 0;
    for (auto &entry : shape.tags)
      if (entry.first.IsSame(e))
        tag = entry.second;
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
        bool outer = indexOf(BRepTools::OuterWire(f), TopAbs_EDGE).Contains(e);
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
// Only carry surviving descendants. Never persist a positional edge index.
static Shape history(BRepBuilderAPI_MakeShape &op, const Shape &src,
                     unsigned tag, const Shape *tool = nullptr) {
  Shape out{op.Shape()};
  auto fresh = indexOf(out.body, TopAbs_EDGE);
  auto prior = indexOf(src.body, TopAbs_EDGE);
  std::set<std::pair<int, unsigned>> links;
  auto propagate = [&](const Shape &input) {
    out.deleted.insert(input.deleted.begin(), input.deleted.end());
    for (const auto &[edge, id] : input.tags) {
      out.deleted.insert(id);
      auto link = [&](const TopoDS_Shape &e) {
        if (int i = fresh.FindIndex(e))
          links.insert({i, id});
      };
      link(edge);
      for (const auto &e : op.Modified(edge))
        link(e);
      for (const auto &generated : op.Generated(edge)) {
        link(generated);
        // Fillets/chamfers report generated faces for the consumed edge.
        // Trace only their new boundaries, never an unchanged neighbour.
        if (generated.ShapeType() == TopAbs_FACE)
          for (TopExp_Explorer it(generated, TopAbs_EDGE); it.More(); it.Next())
            if (!prior.Contains(it.Current()))
              link(it.Current());
      }
    }
  };
  propagate(src);
  if (tool)
    propagate(*tool);
  if (tag)
    for (int i = 1; i <= fresh.Extent(); ++i)
      if (!prior.Contains(fresh(i)))
        links.insert({i, tag});
  for (auto [i, id] : links) {
    out.deleted.erase(id);
    out.tags.emplace_back(fresh(i), id);
  }
  return out;
}
static Data mesh(const TopoDS_Shape &src, double tol) {
  auto copy = BRepBuilderAPI_Copy(src, true, false).Shape();
  BRepMesh_IncrementalMesh build(copy, tol, false, 0.25, false);
  check(build.IsDone(), "mesh failed");
  Data out;
  for (TopExp_Explorer it(copy, TopAbs_FACE); it.More(); it.Next()) {
    auto f = TopoDS::Face(it.Current());
    TopLoc_Location loc;
    auto tri = BRep_Tool::Triangulation(f, loc);
    check(!tri.IsNull(), "unmeshed face");
    for (int i = 1; i <= tri->NbTriangles(); ++i) {
      int a, b, c;
      tri->Triangle(i).Get(a, b, c);
      if (f.Orientation() == TopAbs_REVERSED)
        std::swap(b, c);
      for (int j : {a, b, c}) {
        auto p = tri->Node(j).Transformed(loc.Transformation());
        out.insert(out.end(), {p.X(), p.Y(), p.Z()});
      }
    }
  }
  return out;
}
static void requireBoolean(const BRepAlgoAPI_Algo &op,
                           Shape *result = nullptr) {
  if (op.IsDone() && !op.HasErrors() && !op.HasWarnings())
    return;
  std::ostringstream messages;
  op.DumpErrors(messages);
  op.DumpWarnings(messages);
  if (result && op.IsDone() && !op.HasErrors()) {
    result->warning = messages.str();
    return;
  }
  throw std::runtime_error("boolean: " + messages.str());
}
#include "sections.hxx"

static void invoke(Reply *res, const char *name, const Shape *const *input,
                   size_t n, const double *values, size_t count,
                   const char *path, unsigned tag, const Policy &policy,
                   bool detailed) noexcept {
  try {
    if (!strcmp(name, "drop_shape")) {
      delete input[0];
      return;
    }
    if (!strcmp(name, "drop_data")) {
      delete[] values;
      return;
    }
    std::string op(name);
    Data args, data;
    if (count)
      args.assign(values, values + count);
    Shape result;
    auto v = [&](size_t i) { return args.at(i); };
    auto shape = [&](size_t i) -> const Shape & {
      check(i < n && input && input[i], "missing operand");
      return *input[i];
    };
    auto point = [&](size_t i) { return gp_Pnt(v(i), v(i + 1), v(i + 2)); };
    auto axis = [&](size_t i) { return gp_Dir(v(i), v(i + 1), v(i + 2)); };
    if (detailed && (op == "extrude" || op == "revolve")) {
      auto &profile = shape(0).body;
      check(profile.ShapeType() == TopAbs_FACE &&
                BRepAdaptor_Surface(TopoDS::Face(profile)).GetType() ==
                    GeomAbs_Plane,
            "feature: expected planar region");
    }
    if (detailed && (op == "add" || op == "cut" || op == "intersect")) {
      for (size_t i = 0; i < 2; ++i) {
        auto &body = shape(i).body;
        auto solids = indexOf(body, TopAbs_SOLID);
        check(!solids.IsEmpty(), "topology: boolean requires solid operands");
        if (body.ShapeType() != TopAbs_SOLID)
          validateTopology(body, solids.Extent());
      }
    }
    auto &s = result.body;
    if (op == "box")
      s = BRepPrimAPI_MakeBox(gp_Pnt(-v(0) / 2, -v(1) / 2, -v(2) / 2), v(0),
                              v(1), v(2))
              .Shape();
    else if (op == "cyl")
      s = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(0, 0, -v(1) / 2), gp::DZ()),
                                   v(0), v(1))
              .Shape();
    else if (op == "cone")
      s = BRepPrimAPI_MakeCone(gp_Ax2(gp_Pnt(0, 0, -v(2) / 2), gp::DZ()), v(0),
                               v(1), v(2))
              .Shape();
    else if (op == "sphere")
      s = BRepPrimAPI_MakeSphere(v(0)).Shape();
    else if (op == "torus")
      s = BRepPrimAPI_MakeTorus(v(0), v(1)).Shape();
    else if (op == "circle") {
      BRepBuilderAPI_MakeWire wire(
          BRepBuilderAPI_MakeEdge(gp_Circ(gp::XOY(), v(0))).Edge());
      s = BRepBuilderAPI_MakeFace(wire.Wire()).Shape();
    } else if (op == "profile") {
      BRepBuilderAPI_MakeWire wire;
      gp_Pnt start = point(0), last = start;
      for (size_t i = 3; i < count;) {
        bool arc = v(i++) != 0;
        gp_Pnt next = point(i);
        i += 3;
        if (arc) {
          auto end = point(i);
          i += 3;
          wire.Add(BRepBuilderAPI_MakeEdge(
                       GC_MakeArcOfCircle(last, next, end).Value())
                       .Edge());
          next = end;
        } else
          wire.Add(BRepBuilderAPI_MakeEdge(last, next).Edge());
        last = next;
      }
      if (start.Distance(last) > policy.fuzzy)
        wire.Add(BRepBuilderAPI_MakeEdge(last, start).Edge());
      s = BRepBuilderAPI_MakeFace(wire.Wire(), true).Shape();
      check(BRepCheck_Analyzer(s).IsValid(), "invalid profile");
    } else if (op == "nesting" || op == "perforate" || op == "loft") {
      std::vector<TopoDS_Face> faces;
      for (size_t i = 0; i < n; ++i)
        faces.push_back(sectionFace(shape(i).body));
      if (op == "nesting")
        data = nesting(faces, policy);
      else if (op == "perforate")
        s = perforate(faces, policy);
      else
        s = loftSolid(faces, v(0) != 0, policy);
    } else if (op == "sweep") {
      s = sweepSolid(sectionFace(shape(0).body), args, policy);
    } else if (op == "faces") {
      data = faceInfo(shape(0).body, policy);
    } else if (op == "extrude")
      s = BRepPrimAPI_MakePrism(shape(0).body, gp_Vec(v(0), v(1), v(2)))
              .Shape();
    else if (op == "revolve")
      s = BRepPrimAPI_MakeRevol(shape(0).body, gp_Ax1(gp::Origin(), axis(0)),
                                v(3))
              .Shape();
    else if (op == "compound") {
      TopoDS_Compound c;
      BRep_Builder b;
      b.MakeCompound(c);
      for (size_t i = 0; i < n; ++i) {
        b.Add(c, shape(i).body);
        result.tags.insert(result.tags.end(), shape(i).tags.begin(),
                           shape(i).tags.end());
        result.deleted.insert(shape(i).deleted.begin(), shape(i).deleted.end());
      }
      s = c;
    } else if (op == "add" || op == "cut" || op == "intersect") {
      std::unique_ptr<BRepAlgoAPI_BooleanOperation> b;
      if (op == "cut")
        b = std::make_unique<BRepAlgoAPI_Cut>();
      else if (op == "add")
        b = std::make_unique<BRepAlgoAPI_Fuse>();
      else
        b = std::make_unique<BRepAlgoAPI_Common>();
      NCollection_List<TopoDS_Shape> l, r;
      l.Append(shape(0).body);
      r.Append(shape(1).body);
      b->SetArguments(l);
      b->SetTools(r);
      b->SetNonDestructive(true);
      b->SetFuzzyValue(policy.fuzzy);
      b->Build();
      if (!b->IsDone() || b->HasErrors())
        requireBoolean(*b);
      result = history(*b, shape(0), tag, &shape(1));
      requireBoolean(*b, &result);
      if (!result.warning.empty())
        summary(s, true, policy, false);
    } else if (op == "fillet" || op == "chamfer") {
      auto &src = shape(0);
      auto list = indexOf(src.body, TopAbs_EDGE);
      check(count > 1, "no selected edges");
      auto edge = [&](int i) {
        double j = v(i);
        check(j >= 1 && j <= list.Extent(), "invalid edge");
        return TopoDS::Edge(list(int(j)));
      };
      if (op == "fillet") {
        BRepFilletAPI_MakeFillet f(src.body);
        for (size_t i = 1; i < count; ++i)
          f.Add(v(0), edge(i));
        f.Build();
        check(f.IsDone(), "fillet failed");
        result = history(f, src, tag);
      } else {
        BRepFilletAPI_MakeChamfer f(src.body);
        for (size_t i = 1; i < count; ++i)
          f.Add(v(0), edge(i));
        f.Build();
        check(f.IsDone(), "chamfer failed");
        result = history(f, src, tag);
      }
    } else if (op == "move" || op == "rotate" || op == "mirror") {
      gp_Trsf t;
      if (op == "move")
        t.SetTranslation(gp_Vec(v(0), v(1), v(2)));
      else if (op == "rotate")
        t.SetRotation(gp_Ax1(gp::Origin(), axis(0)), v(3));
      else
        t.SetMirror(gp_Ax2(gp::Origin(), axis(0)));
      BRepBuilderAPI_Transform tr(shape(0).body, t, true);
      result = history(tr, shape(0), 0);
    } else if (op == "summary")
      data = summary(shape(0).body, v(0) != 0, policy, detailed);
    else if (op == "edges")
      data = edges(shape(0), policy);
    else if (op == "member") {
      auto list = indexOf(shape(0).body, TopAbs_SOLID);
      check(v(0) >= 0 && v(0) < list.Extent(), "topology: invalid solid index");
      s = list(int(v(0)) + 1);
      auto edges = indexOf(s, TopAbs_EDGE);
      for (auto &entry : shape(0).tags)
        if (edges.Contains(entry.first))
          result.tags.push_back(entry);
    } else if (op == "history") {
      auto list = indexOf(shape(0).body, TopAbs_EDGE);
      for (auto &[edge, id] : shape(0).tags)
        data.insert(data.end(), {double(list.FindIndex(edge)), double(id)});
      for (unsigned id : shape(0).deleted)
        data.insert(data.end(), {0., double(id)});
    } else if (op == "mesh")
      data = mesh(shape(0).body, v(0));
    else if (op == "footprint" || op == "verify_cut" || op == "overlap") {
      // Exact, non-destructive overlays for read-only solid and footprint checks.
      auto overlay = [&](BRepAlgoAPI_BooleanOperation &op,
                         const TopoDS_Shape &a, const TopoDS_Shape &b) {
        NCollection_List<TopoDS_Shape> l, r;
        l.Append(a);
        r.Append(b);
        op.SetArguments(l);
        op.SetTools(r);
        op.SetNonDestructive(true);
        op.SetFuzzyValue(policy.fuzzy);
        op.Build();
        requireBoolean(op);
        return op.Shape();
      };
      auto common = [&](const TopoDS_Shape &a, const TopoDS_Shape &b) {
        BRepAlgoAPI_Common intersection;
        return overlay(intersection, a, b);
      };
      auto area = [&](const TopoDS_Shape &f) {
        GProp_GProps props;
        BRepGProp::SurfaceProperties(f, props, policy.integration, false);
        return props.Mass();
      };
      if (op == "overlap") {
        const auto shared = common(shape(0).body, shape(1).body);
        if (TopExp_Explorer(shared, TopAbs_SOLID).More()) {
          const auto info = summary(shared, true, policy, true);
          data = {info[1], info[14]}; // volume and integration error in mm^3
        } else {
          data = {0., 0.}; // contact alone has no common solid
        }
      } else if (op == "verify_cut") {
        auto &body = shape(0).body;
        auto &tool = shape(1).body;
        check(!TopExp_Explorer(common(body, tool), TopAbs_SOLID).More(),
              "feature: material left in cutter");
        for (size_t k = 0; k < count; k += 6) {
          gp_Pln plane(point(k), axis(k + 3));
          bool found = false;
          for (TopExp_Explorer it(tool, TopAbs_FACE); it.More(); it.Next()) {
            auto f = TopoDS::Face(it.Current());
            BRepAdaptor_Surface surf(f);
            if (surf.GetType() != GeomAbs_Plane ||
                !plane.Contains(surf.Plane().Location(), policy.length) ||
                !plane.Axis().Direction().IsParallel(
                    surf.Plane().Axis().Direction(), policy.direction))
              continue;
            // A pinhole can be smaller than the integration allowance of a
            // large floor. Check the missing region itself at B-Rep precision.
            BRepAlgoAPI_Cut difference;
            auto missing = overlay(difference, f, body);
            check(!TopExp_Explorer(missing, TopAbs_FACE).More(),
                  "feature: opening in floor or shoulder; use cut");
            double expected = area(f), actual = area(common(f, body));
            check(expected > 0 && std::abs(expected - actual) <=
                                      policy.area + expected * policy.relative,
                  "feature: broken floor or shoulder; use cut for an opening");
            found = true;
          }
          check(found, "feature: missing floor or shoulder");
        }
      } else {
        auto plane = BRepBuilderAPI_MakeFace(gp_Pln(point(0), axis(3))).Face();
        auto section = common(plane, shape(0).body);
        double full = area(section);
        check(full > 0, "feature: empty tool section");
        auto land = common(plane, shape(1).body);
        double covered = area(common(section, land));
        // Internal partitions of a coplanar support are not boundaries.
        auto perimeter = [](const TopoDS_Shape &region) {
          auto edges = indexOf(region, TopAbs_EDGE);
          std::vector<int> visits(edges.Extent() + 1);
          for (TopExp_Explorer it(region, TopAbs_EDGE); it.More(); it.Next())
            ++visits[edges.FindIndex(it.Current())];
          TopoDS_Compound boundary;
          BRep_Builder builder;
          builder.MakeCompound(boundary);
          for (int i = 1; i <= edges.Extent(); ++i)
            if (visits[i] == 1)
              builder.Add(boundary, edges(i));
          return boundary;
        };
        if (detailed && covered > 0.) {
          // Compare the full footprint to the support perimeter. Two
          // disjoint outlines could otherwise hide a small enclosed opening.
          BRepExtrema_DistShapeShape gap(section, perimeter(land));
          check(gap.IsDone() && gap.Value() > policy.length,
                "feature: cutter touches or crosses the boundary; use cut");
        }
        data = {full, covered};
      }
    } else if (op == "distance") {
      BRepExtrema_DistShapeShape d(shape(0).body, shape(1).body);
      check(d.IsDone(), "distance failed");
      data = {d.Value()};
    } else if (op == "section") {
      BRepAlgoAPI_Section sec(shape(0).body, gp_Pln(point(0), axis(3)));
      check(sec.IsDone(), "section failed");
      GProp_GProps g;
      BRepGProp::LinearProperties(sec.Shape(), g);
      data = {double(indexOf(sec.Shape(), TopAbs_EDGE).Extent()), g.Mass()};
    } else if (op == "step") {
      STEPControl_Writer w;
      check(w.Transfer(shape(0).body, STEPControl_AsIs) == IFSelect_RetDone,
            "STEP transfer failed");
      check(w.Write(path) == IFSelect_RetDone, "STEP write failed");
    } else if (op == "read_step") {
      STEPControl_Reader r;
      check(r.ReadFile(path) == IFSelect_RetDone && r.TransferRoots() > 0,
            "STEP read failed");
      s = r.OneShape();
    } else if (op == "brep")
      check(BRepTools::Write(shape(0).body, path), "BREP write failed");
    else if (op == "read_brep") {
      BRep_Builder b;
      check(BRepTools::Read(s, path, b), "BREP read failed");
    } else
      throw std::runtime_error("unknown bridge operation");
    if (!s.IsNull())
      res->shape = new Shape(std::move(result));
    if (!data.empty()) {
      res->data = new double[data.size()];
      res->count = data.size();
      std::copy(data.begin(), data.end(), res->data);
    }
  } catch (const Standard_Failure &ex) {
    snprintf(res->error, sizeof res->error, "OCCT: %s", ex.GetMessageString());
  } catch (const std::exception &ex) {
    snprintf(res->error, sizeof res->error, "%s", ex.what());
  } catch (...) {
    strcpy_s(res->error, "unknown OCCT error");
  }
}

extern "C" void forge_v1(Reply *res, const char *name,
                         const Shape *const *input, size_t n,
                         const double *values, size_t count, const char *path,
                         unsigned tag) noexcept {
  invoke(res, name, input, n, values, count, path, tag, defaults, false);
}
extern "C" void forge_v2(ReplyV2 *out, const RequestV2 *req) noexcept {
  static constexpr const char *ops[] = {
#define FORGE_OP(name, id) #name,
#include "operations.inc"
#undef FORGE_OP
  };
  if (!out)
    return;
  *out = {};
  if (!req || req->version != 2 || req->size != sizeof(RequestV2) ||
      unsigned(req->op) >= std::size(ops)) {
    out->status = 1;
    strcpy_s(out->payload.error, "invalid ABI request");
    return;
  }
  auto &r = out->payload;
  if ((req->count && !req->values) || (req->n && !req->input) ||
      (req->op == Operation::drop_shape && req->n != 1) ||
      (req->op >= Operation::step && req->op <= Operation::read_brep &&
       !req->path)) {
    out->status = 1;
    strcpy_s(r.error, "invalid ABI buffers");
    return;
  }
  invoke(&r, ops[unsigned(req->op)], req->input, req->n, req->values,
         req->count, req->path, req->tag, req->tolerance, true);
  if (r.error[0]) {
    out->status = !strncmp(r.error, "measurement:", 12) ? 2
                  : !strncmp(r.error, "topology:", 9)   ? 3
                  : !strncmp(r.error, "boolean:", 8)    ? 4
                  : !strncmp(r.error, "feature:", 8)    ? 5
                                                        : 1;
  }
  out->kind = r.shape ? 1 : r.data ? 2 : 0;
  if (r.shape)
    snprintf(out->warning, sizeof out->warning, "%s", r.shape->warning.c_str());
}
