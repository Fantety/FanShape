#include "internal.hxx"
#include <BRepAdaptor_Surface.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepGProp.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <GProp_GProps.hxx>
#include <NCollection_List.hxx>
#include <gp_Cylinder.hxx>

// Check analytic supports, not distances between arbitrary trim edges. A
// mitred corner can extend beyond the trimmed domain of its source face.
static void verifyOffset(const TopoDS_Face &base, const TopoDS_Face &wall,
                         double offset, const Policy &p) {
  BRepAdaptor_Surface a(base), b(wall);
  if (a.GetType() == GeomAbs_Plane) {
    check(b.GetType() == GeomAbs_Plane, Status::Feature,
          "shell lost a planar wall");
    const auto plane = a.Plane();
    auto normal = plane.Axis().Direction();
    if ((!plane.Direct()) != (base.Orientation() == TopAbs_REVERSED))
      normal.Reverse();
    const auto d = gp_Vec(plane.Location(), b.Plane().Location());
    const double actual = d.Dot(gp_Vec(normal));
    if (!normal.IsParallel(b.Plane().Axis().Direction(), p.direction) ||
        std::abs(actual - offset) > p.length)
      throw BridgeError(Status::Measurement,
                        "expected planar offset " + std::to_string(offset) +
                            ", got " + std::to_string(actual));
  } else if (a.GetType() == GeomAbs_Cylinder) {
    check(b.GetType() == GeomAbs_Cylinder, Status::Feature,
          "shell lost a cylindrical wall");
    const auto x = a.Cylinder(), y = b.Cylinder();
    const bool inside = (!x.Direct()) != (base.Orientation() == TopAbs_REVERSED);
    const double r = x.Radius() + (inside ? -offset : offset);
    check(r > p.length && std::abs(y.Radius() - r) <= p.length &&
              x.Axis().IsCoaxial(y.Axis(), p.direction, p.length),
          Status::Measurement, "incorrect cylindrical wall offset");
  }
}

Shape shellSolid(const Shape &input, const Data &args, unsigned tag,
                 const Policy &p) {
  check(args.size() > 1 && std::isfinite(args[0]) &&
            std::abs(args[0]) > p.length,
        Status::Feature, "shell needs a nonzero offset and opening faces");
  const auto solids = indexOf(input.body, TopAbs_SOLID);
  check(solids.Extent() == 1, Status::Feature, "shell needs one solid");
  validateTopology(input.body, 1);
  // Offset construction may update tolerances and pcurves. Do not expose
  // those changes to cached nodes, other parts or a rolled-back session.
  BRepBuilderAPI_Copy copy(solids(1), true, false);
  Shape source{copy.Shape()};
  source.deleted = input.deleted;
  for (const auto &[edge, id] : input.tags)
    source.tags.emplace_back(copy.ModifiedShape(edge), id);
  const auto faces = indexOf(input.body, TopAbs_FACE);
  std::set<int> selected;
  NCollection_List<TopoDS_Shape> closing;
  for (size_t i = 1; i < args.size(); ++i) {
    const double id = args[i];
    check(id >= 1 && id <= faces.Extent() && std::floor(id) == id &&
              selected.insert(int(id)).second,
          Status::Feature, "invalid or repeated shell opening");
    closing.Append(copy.ModifiedShape(faces(int(id))));
  }
  check(int(selected.size()) < faces.Extent(), Status::Feature,
        "shell must retain a wall");
  BRepOffsetAPI_MakeThickSolid make;
  make.MakeThickSolidByJoin(source.body, closing, args[0], p.fuzzy,
                            BRepOffset_Skin, false, false, GeomAbs_Intersection);
  check(make.IsDone() && !make.Shape().IsNull(), Status::Feature,
        "offset failed; reduce thickness or simplify openings");
  const auto &result = make.Shape();
  check(summary(result, true, p, true)[0] == 1, Status::Topology,
        "shell did not produce a single solid");
  const auto fresh = indexOf(result, TopAbs_FACE);
  for (int i = 1; i <= faces.Extent(); ++i) {
    auto base = TopoDS::Face(copy.ModifiedShape(faces(i)));
    base.Orientation(faces(i).Orientation());
    const bool opening = selected.count(i) != 0;
    const auto &images = opening ? make.Modified(base) : make.Generated(base);
    bool found = false;
    double rimArea = 0;
    for (const auto &image : images) {
      if (image.ShapeType() != TopAbs_FACE || !fresh.Contains(image))
        continue;
      found = true;
      verifyOffset(base, TopoDS::Face(image), opening ? 0. : args[0], p);
      if (opening) {
        GProp_GProps props;
        BRepGProp::SurfaceProperties(image, props, p.integration, false);
        rimArea += props.Mass();
      }
    }
    check(found, Status::Feature,
          opening ? "missing opening rim" : "wall collapsed or offset is missing");
    if (opening && args[0] < 0) {
      GProp_GProps props;
      BRepGProp::SurfaceProperties(base, props, p.integration, false);
      check(rimArea > p.area && props.Mass() - rimArea > p.area,
            Status::Feature, "shell opening collapsed");
    }
  }
  return history(make, source, tag);
}
