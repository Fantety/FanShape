#include "internal.hxx"
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRep_Builder.hxx>
#include <GProp_GProps.hxx>
#include <NCollection_List.hxx>
#include <TopoDS_Compound.hxx>

Data overlayQuery(Operation op, const TopoDS_Shape &first,
                  const TopoDS_Shape &second, const Data &args,
                  const Policy &policy, bool detailed) {
  Data data;
  auto point = [&](size_t i) {
    return gp_Pnt(args.at(i), args.at(i + 1), args.at(i + 2));
  };
  auto axis = [&](size_t i) {
    return gp_Dir(args.at(i), args.at(i + 1), args.at(i + 2));
  };
  // Exact, non-destructive overlays for read-only solid and footprint checks.
  auto overlay = [&](BRepAlgoAPI_BooleanOperation &op, const TopoDS_Shape &a,
                     const TopoDS_Shape &b) {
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
  if (op == Operation::overlap) {
    const auto shared = common(first, second);
    if (TopExp_Explorer(shared, TopAbs_SOLID).More()) {
      const auto info = summary(shared, true, policy, true);
      data = {info[1], info[14]}; // volume and integration error in mm^3
    } else {
      data = {0., 0.}; // contact alone has no common solid
    }
  } else if (op == Operation::verify_cut) {
    auto &body = first;
    auto &tool = second;
    check(!TopExp_Explorer(common(body, tool), TopAbs_SOLID).More(),
          Status::Feature, "material left in cutter");
    for (size_t k = 0; k < args.size(); k += 6) {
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
        check(!TopExp_Explorer(missing, TopAbs_FACE).More(), Status::Feature,
              "opening in floor or shoulder; use cut");
        double expected = area(f), actual = area(common(f, body));
        check(expected > 0 && std::abs(expected - actual) <=
                                  policy.area + expected * policy.relative,
              Status::Feature,
              "broken floor or shoulder; use cut for an opening");
        found = true;
      }
      check(found, Status::Feature, "missing floor or shoulder");
    }
  } else {
    auto plane = BRepBuilderAPI_MakeFace(gp_Pln(point(0), axis(3))).Face();
    auto section = common(plane, first);
    double full = area(section);
    check(full > 0, Status::Feature, "empty tool section");
    auto land = common(plane, second);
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
      check(gap.IsDone() && gap.Value() > policy.length, Status::Feature,
            "cutter touches or crosses the boundary; use cut");
    }
    data = {full, covered};
  }
  return data;
}
