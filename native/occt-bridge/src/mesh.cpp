#include "internal.hxx"
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepLib.hxx>
#include <BRepLib_ToolTriangulatedShape.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <Standard_Failure.hxx>

// A single candidate. Never reuse a triangulation (or attach one to the
// authoritative shape), even when retrying with a smaller deflection.
Data meshSample(const TopoDS_Shape &src, const Data &args) {
  check(args.size() == 5 && std::isfinite(args[0]) && args[0] > 0 &&
            args[1] > 0 && args[1] <= 180 && args[2] > 0 && args[2] <= 180 &&
            args[3] >= 1 && args[3] <= 4294967295. && std::floor(args[3]) == args[3] &&
            (args[4] == 0 || args[4] == 1), "invalid mesh settings");
  const bool shading = args[4] != 0;
  const auto limit = size_t(args[3]);
  constexpr double radians = 3.14159265358979323846 / 180.;
  IMeshTools_Parameters params;
  params.Deflection = params.DeflectionInterior = args[0];
  params.Angle = args[1] * radians;
  params.AngleInterior = args[2] * radians;
  params.EnableControlSurfaceDeflectionAllSurfaces = true;
  auto copy = BRepBuilderAPI_Copy(src, true, false).Shape();
  BRepMesh_IncrementalMesh build(copy, params);
  check(build.IsDone(), "mesh failed");

  size_t count = 0;
  bool measured = true;
  for (TopExp_Explorer it(copy, TopAbs_FACE); it.More(); it.Next()) {
    const auto &face = TopoDS::Face(it.Current());
    TopLoc_Location loc;
    const auto &tri = BRep_Tool::Triangulation(face, loc);
    check(!tri.IsNull() && tri->NbTriangles() > 0, "unmeshed face");
    count += tri->NbTriangles();
    check(count <= limit, Status::Budget, "mesh triangle budget exceeded");
    measured &= tri->HasUVNodes() && BRep_Tool::IsGeometric(face);
  }
  try {
    BRepLib::UpdateDeflection(copy);
  } catch (const Standard_Failure &) {
    measured = false;
  }

  // [sampled max (-1 if unknown), fallback corners, triangle count], followed
  // by three XYZ[+normal XYZ] records per triangle, in outward winding order.
  Data out(3, 0.);
  out.reserve(3 + count * (shading ? 18 : 9));
  for (TopExp_Explorer it(copy, TopAbs_FACE); it.More(); it.Next()) {
    const auto &face = TopoDS::Face(it.Current());
    TopLoc_Location loc;
    const auto &tri = BRep_Tool::Triangulation(face, loc);
    const auto &tr = loc.Transformation();
    const double d = tri->Deflection();
    measured &= std::isfinite(d) && d >= 0;
    out[0] = std::max(out[0], d);
    const bool reversed = face.Orientation() == TopAbs_REVERSED;
    bool normals = shading && tri->HasUVNodes() && BRep_Tool::IsGeometric(face);
    if (normals) {
      try {
        BRepLib_ToolTriangulatedShape::ComputeNormals(face, tri);
        normals = tri->HasNormals();
      } catch (const Standard_Failure &) {
        normals = false;
      }
    }
    const auto start = out.size();
    for (int i = 1; i <= tri->NbTriangles(); ++i) {
      int ids[3];
      tri->Triangle(i).Get(ids[0], ids[1], ids[2]);
      if (reversed != tr.IsNegative())
        std::swap(ids[1], ids[2]);
      gp_Pnt points[3];
      for (int k = 0; k < 3; ++k)
        points[k] = tri->Node(ids[k]).Transformed(tr);
      gp_Vec flat = gp_Vec(points[0], points[1]).Crossed(gp_Vec(points[0], points[2]));
      // Parametric poles may be represented by two coincident UV boundary nodes.
      if (flat.SquareMagnitude() == 0.)
        continue;
      flat /= flat.Magnitude();
      for (int k = 0; k < 3; ++k) {
        const auto &p = points[k];
        out.insert(out.end(), {p.X(), p.Y(), p.Z()});
        if (!shading)
          continue;
        gp_Vec n(0., 0., 0.);
        if (normals) {
          NCollection_Vec3<float> raw;
          tri->Normal(ids[k], raw);
          n = gp_Vec(raw.x(), raw.y(), raw.z()).Transformed(tr);
          if (reversed)
            n.Reverse();
        }
        const double len = n.Magnitude();
        if (std::isfinite(len) && len > 1.e-12 && n.Dot(flat) > 0.) {
          n /= len;
        } else {
          n = flat;
          ++out[1];
        }
        out.insert(out.end(), {n.X(), n.Y(), n.Z()});
      }
      ++out[2];
    }
    check(out.size() > start, "degenerate mesh face");
  }
  if (!measured)
    out[0] = -1.;
  return out;
}
