#include "internal.hxx"
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepTools.hxx>
#include <BRep_Builder.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <NCollection_List.hxx>
#include <Precision.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Circ.hxx>

// Disk sweeps on analytic edges provide both erosion and dilation. Unlike a
// parallel wire, the union of these strips survives split/vanishing regions,
// crossing ribs, and an offset larger than the radius of a concave arc.
namespace {
using Shapes = NCollection_List<TopoDS_Shape>;
const gp_Pln xy(gp::Origin(), gp::DZ());

TopoDS_Edge line(const gp_Pnt &a, const gp_Pnt &b) {
  return BRepBuilderAPI_MakeEdge(a, b).Edge();
}
TopoDS_Edge circle(const gp_Pnt &center, double radius) {
  return BRepBuilderAPI_MakeEdge(gp_Circ(gp_Ax2(center, gp::DZ()), radius)).Edge();
}
TopoDS_Face disk(const gp_Pnt &center, double radius) {
  auto ring = BRepBuilderAPI_MakeWire(circle(center, radius)).Wire();
  return BRepBuilderAPI_MakeFace(xy, ring).Face();
}

struct Bands {
  const Policy &p;
  Shapes pieces;
  std::vector<std::pair<gp_Pnt, double>> ends;

  void cap(const gp_Pnt &point, double r) {
    for (const auto &[q, radius] : ends)
      if (r == radius && point.Distance(q) <= p.fuzzy)
        return;
    ends.emplace_back(point, r);
    pieces.Append(disk(point, r));
  }

  void stroke(const TopoDS_Edge &edge, double r) {
    BRepAdaptor_Curve c(edge);
    const double lo = c.FirstParameter(), hi = c.LastParameter();
    const auto a = c.Value(lo), b = c.Value(hi);
    check(xy.Contains(a, p.length) && xy.Contains(b, p.length),
          Status::Feature, "nonplanar clearance boundary");
    BRepBuilderAPI_MakeWire wire;
    if (c.GetType() == GeomAbs_Line) {
      check(a.Distance(b) > p.fuzzy, Status::Feature, "degenerate straight segment");
      auto n = gp_Vec(gp::DZ()).Crossed(gp_Vec(a, b)).Normalized() * r;
      auto al = a.Translated(n), ar = a.Translated(-n);
      auto bl = b.Translated(n), br = b.Translated(-n);
      wire.Add(line(al, ar));
      wire.Add(line(ar, br));
      wire.Add(line(br, bl));
      wire.Add(line(bl, al));
    } else {
      check(c.GetType() == GeomAbs_Circle, Status::Feature,
            "lighten supports only line and circular boundaries");
      const auto arc = c.Circle();
      const auto center = arc.Location();
      const auto inner = arc.Radius() - r, outer = arc.Radius() + r;
      if (BRep_Tool::IsClosed(edge)) {
        auto rim = BRepBuilderAPI_MakeWire(circle(center, outer)).Wire();
        BRepBuilderAPI_MakeFace ring(xy, rim);
        if (inner > p.fuzzy) {
          auto hole = BRepBuilderAPI_MakeWire(circle(center, inner)).Wire();
          hole.Reverse();
          ring.Add(hole);
        }
        pieces.Append(ring.Face());
        return;
      }
      const auto out = BRepBuilderAPI_MakeEdge(gp_Circ(arc.Position(), outer), lo, hi).Edge();
      const auto da = gp_Vec(center, a).Normalized(), db = gp_Vec(center, b).Normalized();
      const auto ai = center.Translated(da * (inner > p.fuzzy ? inner : 0.));
      const auto bi = center.Translated(db * (inner > p.fuzzy ? inner : 0.));
      wire.Add(out);
      wire.Add(line(center.Translated(db * outer), bi));
      if (inner > p.fuzzy) {
        auto in = BRepBuilderAPI_MakeEdge(gp_Circ(arc.Position(), inner), lo, hi).Edge();
        in.Reverse();
        wire.Add(in);
      }
      wire.Add(line(ai, center.Translated(da * outer)));
    }
    check(wire.IsDone() && BRep_Tool::IsClosed(wire.Wire()), Status::Feature,
          "cannot close clearance band");
    pieces.Append(BRepBuilderAPI_MakeFace(xy, wire.Wire()).Face());
    cap(a, r);
    cap(b, r);
  }

  void boundary(const TopoDS_Shape &shape, double r) {
    for (TopExp_Explorer e(shape, TopAbs_EDGE); e.More(); e.Next())
      stroke(TopoDS::Edge(e.Current()), r);
  }
};

template <class Op>
TopoDS_Shape overlay(const TopoDS_Shape &base, const Shapes &tools,
                     const Policy &p) {
  Shapes args;
  args.Append(base);
  Op op;
  op.SetArguments(args);
  op.SetTools(tools);
  op.SetNonDestructive(true);
  op.SetFuzzyValue(p.fuzzy);
  op.Build();
  requireBoolean(op);
  op.SimplifyResult();
  requireBoolean(op);
  return op.Shape();
}

// Only two opposed caps and straight, normal walls are admitted. This also
// excludes hidden voids, rear recesses, tapers, counterbores and stepped stock.
TopoDS_Face plate(const TopoDS_Shape &stock, const Policy &p) {
  check(indexOf(stock, TopAbs_SOLID).Extent() == 1, Status::Feature,
        "lighten requires one extruded plate");
  // A small taper can accumulate a significant lateral drift through thick
  // stock. Require actual extrusion axes, not a loose direction match.
  const double angular = Precision::Angular();
  TopoDS_Face top;
  int bottoms = 0;
  for (TopExp_Explorer it(stock, TopAbs_FACE); it.More(); it.Next()) {
    auto f = TopoDS::Face(it.Current());
    BRepAdaptor_Surface surface(f);
    if (surface.GetType() == GeomAbs_Cylinder &&
        surface.Cylinder().Axis().Direction().IsParallel(gp::DZ(), angular))
      continue;
    check(surface.GetType() == GeomAbs_Plane, Status::Feature,
          "lighten needs constant thickness and straight or circular walls");
    auto plane = surface.Plane();
    auto normal = outwardNormal(f, plane);
    if (normal.IsNormal(gp::DZ(), angular))
      continue;
    check(normal.IsParallel(gp::DZ(), angular), Status::Feature,
          "lighten requires perpendicular walls");
    if (normal.Z() < 0.) {
      ++bottoms;
    } else {
      check(top.IsNull() && xy.Contains(plane.Location(), p.length), Status::Feature,
            "lighten requires a unique flat entry face");
      top = f;
    }
  }
  check(!top.IsNull() && bottoms == 1, Status::Feature,
        "lighten requires a constant-thickness plate without recesses");
  return TopoDS::Face(BRepBuilderAPI_Copy(top, true, false).Shape());
}

void verifyGap(const TopoDS_Shape &area, const TopoDS_Shape &boundary,
               double gap, const Policy &p) {
  BRepExtrema_DistShapeShape d(area, boundary);
  check(d.IsDone() && d.Value() + p.length >= gap, Status::Measurement,
        "lighten would violate requested wall or rib clearance");
}
} // namespace

TopoDS_Shape clearancePrisms(const TopoDS_Shape &stock,
                              const std::vector<TopoDS_Face> &keep,
                              const Data &args, const Policy &p) {
  check(args.size() >= 5, Status::Feature, "invalid clearance parameters");
  const auto wall = args[0], hole = args[1], tool = args[2], rib = args[3], height = args[4];
  check(wall > p.length && hole > p.length && tool > p.length &&
            (args.size() == 5 || rib > p.length) && height > p.length,
        Status::Feature, "clearance dimensions must exceed tolerance");
  const auto face = plate(stock, p);
  auto outer = BRepTools::OuterWire(face);
  check(!outer.IsNull(), Status::Feature, "missing outer plate boundary");
  Bands blocked{p};
  std::vector<std::pair<TopoDS_Shape, double>> checks;
  auto reserve = [&](const TopoDS_Shape &boundary, double margin) {
    blocked.boundary(boundary, margin + tool);
    checks.emplace_back(boundary, margin);
  };
  size_t count = indexOf(face, TopAbs_EDGE).Extent();
  for (const auto &f : keep)
    count += indexOf(f, TopAbs_EDGE).Extent();
  check(count <= 192, Status::Budget, "lighten boundary limit: 192 edges");
  for (TopExp_Explorer w(face, TopAbs_WIRE); w.More(); w.Next())
    reserve(w.Current(), w.Current().IsSame(outer) ? wall : hole);
  for (const auto &f : keep) {
    auto plane = BRepAdaptor_Surface(f).Plane();
    check(plane.Axis().Direction().IsParallel(gp::DZ(), p.direction) &&
              xy.Contains(plane.Location(), p.length), Status::Feature,
          "keepout must lie in local XY");
    blocked.pieces.Append(f);
    blocked.boundary(f, tool);
  }
  size_t i = 5, segments = 0, path = 0;
  auto point = [&]() {
    gp_Pnt pt(args.at(i), args.at(i + 1), 0.);
    check(std::abs(args.at(i + 2)) <= p.fuzzy, Status::Feature,
          "rib paths must lie in local XY");
    i += 3;
    return pt;
  };
  while (i < args.size()) {
    auto n = args.at(i++);
    check(n >= 1 && n <= 128 && std::floor(n) == n && segments + n <= 128,
          Status::Budget, "lighten rib limit: 128 segments");
    segments += size_t(n);
    auto last = point();
    for (int j = 0; j < int(n); ++j) {
      auto kind = args.at(i++);
      auto next = point();
      TopoDS_Edge edge;
      if (kind == 1.) {
        auto end = point();
        GC_MakeArcOfCircle arc(last, next, end);
        if (!arc.IsDone())
          throw BridgeError(Status::Feature, "ribs[" + std::to_string(path) +
                            "] segment " + std::to_string(j) + ": degenerate arc");
        edge = BRepBuilderAPI_MakeEdge(arc.Value()).Edge();
        next = end;
      } else {
        check(kind == 0. && last.Distance(next) > p.length, Status::Feature,
              "invalid rib line");
        edge = line(last, next);
      }
      reserve(edge, rib);
      last = next;
    }
    ++path;
  }
  // Erode once using the sum of the protected margin and the tool radius.
  auto centers = overlay<BRepAlgoAPI_Cut>(face, blocked.pieces, p);
  check(TopExp_Explorer(centers, TopAbs_FACE).More(), Status::Feature,
        "no usable tool-center region; reduce tool_r or reserved widths");
  check(indexOf(centers, TopAbs_EDGE).Extent() <= 512, Status::Budget,
        "lighten tool-center boundary too complex");
  // The union of all accessible cutter disks rounds internal corners. Fuse
  // across center components too: narrow necks can make their sweeps overlap.
  Bands sweep{p};
  sweep.boundary(centers, tool);
  auto cut = overlay<BRepAlgoAPI_Fuse>(centers, sweep.pieces, p);
  const auto regions = indexOf(cut, TopAbs_FACE);
  check(!regions.IsEmpty() && BRepCheck_Analyzer(cut).IsValid(), Status::Feature,
        "invalid accessible cutting region");
  check(regions.Extent() <= 128, Status::Budget, "lighten pocket limit: 128");
  for (const auto &[boundary, gap] : checks)
    verifyGap(cut, boundary, gap, p);
  if (!keep.empty()) {
    Shapes protectedFaces;
    for (const auto &f : keep)
      protectedFaces.Append(f);
    auto overlap = overlay<BRepAlgoAPI_Common>(cut, protectedFaces, p);
    check(!TopExp_Explorer(overlap, TopAbs_FACE).More(), Status::Measurement,
          "lighten would cut into a keepout");
  }
  TopoDS_Compound tools;
  BRep_Builder builder;
  builder.MakeCompound(tools);
  for (int j = 1; j <= regions.Extent(); ++j) {
    const auto prism = BRepPrimAPI_MakePrism(regions(j), gp_Vec(0, 0, -height)).Shape();
    builder.Add(tools, prism);
  }
  return tools;
}
