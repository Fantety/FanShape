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
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>
#include <algorithm>
#include <cmath>
#include <gp_Circ.hxx>
#include <gp_Pln.hxx>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

static_assert(OCC_VERSION_MAJOR == 8 && OCC_VERSION_MINOR == 0 &&
                  OCC_VERSION_MAINTENANCE == 2,
              "OCCT 8.0.2 required");
using Tags = std::vector<std::pair<TopoDS_Shape, unsigned>>;
struct Shape {
  TopoDS_Shape body;
  Tags tags;
};
using Data = std::vector<double>;
static void check(bool ok, const char *msg) {
  if (!ok)
    throw std::runtime_error(msg);
}
static Bnd_Box bounds(const TopoDS_Shape &s) {
  Bnd_Box b;
  BRepBndLib::AddOptimal(s, b, false, false);
  return b;
}
static NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>
indexOf(const TopoDS_Shape &s, TopAbs_ShapeEnum kind) {
  NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> map;
  TopExp::MapShapes(s, kind, map);
  return map;
}
static Data summary(const TopoDS_Shape &s, bool deep) {
  auto solids = indexOf(s, TopAbs_SOLID);
  check(solids.Extent() > 0, "no solid");
  for (TopExp_Explorer it(s, TopAbs_SHELL); it.More(); it.Next())
    check(BRep_Tool::IsClosed(it.Current()), "open shell");
  check(BRepCheck_Analyzer(s).IsValid(), "B-Rep validation failed");
  if (deep) {
    BOPAlgo_ArgumentAnalyzer analyzer;
    analyzer.SetShape1(s);
    analyzer.SelfInterMode() = true;
    analyzer.Perform();
    check(!analyzer.HasFaulty() && !analyzer.HasErrors(),
          "deep check failed: self-intersection or faulty shape");
  }
  GProp_GProps v, a;
  BRepGProp::VolumeProperties(s, v, true, false, false);
  BRepGProp::SurfaceProperties(s, a, false, false);
  check(v.Mass() > 0 && std::isfinite(v.Mass()), "non-positive volume");
  auto c = v.CentreOfMass();
  double x, y, z, u, w, h;
  bounds(s).Get(x, y, z, u, w, h);
  return {double(solids.Extent()),
          v.Mass(),
          a.Mass(),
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
}
static Data edges(const Shape &shape) {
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
  auto box = bounds(s);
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
      // Two planar neighbours can have different normals. Retain both for selectors.
      for (int k = 0; k < 3; ++k)
        if (std::abs(dir.Coord(k + 1)) > 0.999999)
          adj |= 4 << k;
      if (std::abs(dir.Z()) > 0.999999) {
        bool outer = indexOf(BRepTools::OuterWire(f), TopAbs_EDGE).Contains(e);
        double z = surf.Plane().Location().Z();
        if (std::abs(z - box.CornerMax().Z()) < 1e-5)
          rim = outer ? 1 : 2;
        if (std::abs(z - box.CornerMin().Z()) < 1e-5)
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
                     unsigned tag) {
  Shape out{op.Shape()};
  auto fresh = indexOf(out.body, TopAbs_EDGE);
  auto prior = indexOf(src.body, TopAbs_EDGE);
  for (auto &entry : src.tags) {
    if (fresh.Contains(entry.first))
      out.tags.push_back(entry);
    if (!op.IsDeleted(entry.first))
      for (auto &m : op.Modified(entry.first))
        if (fresh.Contains(m))
          out.tags.push_back({m, entry.second});
  }
  if (tag) {
    for (int i = 1; i <= fresh.Extent(); ++i)
      if (!prior.Contains(fresh(i)) &&
          std::none_of(out.tags.begin(), out.tags.end(),
                       [&](auto &e) { return fresh(i).IsSame(e.first); }))
        out.tags.push_back({fresh(i), tag});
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
extern "C" void forge_v1(Reply *res, const char *name,
                         const Shape *const *input, size_t n,
                         const double *values, size_t count, const char *path,
                         unsigned tag) noexcept {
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
    Data args(values, values + count), data;
    Shape result;
    auto v = [&](size_t i) { return args.at(i); };
    auto shape = [&](size_t i) -> const Shape & {
      check(i < n, "missing operand");
      return *input[i];
    };
    auto point = [&](size_t i) { return gp_Pnt(v(i), v(i + 1), v(i + 2)); };
    auto axis = [&](size_t i) { return gp_Dir(v(i), v(i + 1), v(i + 2)); };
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
      if (start.Distance(last) > 1e-7)
        wire.Add(BRepBuilderAPI_MakeEdge(last, start).Edge());
      s = BRepBuilderAPI_MakeFace(wire.Wire(), true).Shape();
      check(BRepCheck_Analyzer(s).IsValid(), "invalid profile");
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
      for (size_t i = 0; i < n; ++i)
        b.Add(c, shape(i).body);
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
      b->Build();
      check(b->IsDone() && !b->HasErrors(), "boolean failed");
      result = history(*b, shape(0), tag);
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
      data = summary(shape(0).body, v(0) != 0);
    else if (op == "edges")
      data = edges(shape(0));
    else if (op == "mesh")
      data = mesh(shape(0).body, v(0));
    else if (op == "footprint") {
      // Intersect the exact entry footprint with the stock, including internal
      // openings.
      auto common = [](const TopoDS_Shape &a, const TopoDS_Shape &b) {
        BRepAlgoAPI_Common cut;
        NCollection_List<TopoDS_Shape> l, r;
        l.Append(a);
        r.Append(b);
        cut.SetArguments(l);
        cut.SetTools(r);
        cut.SetNonDestructive(true);
        cut.Build();
        check(cut.IsDone() && !cut.HasErrors(), "section intersection failed");
        return cut.Shape();
      };
      auto plane = BRepBuilderAPI_MakeFace(gp_Pln(point(0), axis(3))).Face();
      auto section = common(plane, shape(0).body);
      GProp_GProps full, covered;
      BRepGProp::SurfaceProperties(section, full, false, false);
      check(full.Mass() > 0, "empty tool section");
      BRepGProp::SurfaceProperties(common(section, shape(1).body), covered,
                                   false, false);
      data = {full.Mass(), covered.Mass()};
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
    snprintf(res->error, sizeof res->error, "bridge: %s", ex.what());
  } catch (...) {
    strcpy_s(res->error, "unknown OCCT error");
  }
}
