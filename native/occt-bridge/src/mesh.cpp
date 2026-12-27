#include "internal.hxx"
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepLib.hxx>
#include <BRepLib_ToolTriangulatedShape.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <OSD_Parallel.hxx>
#include <OSD_ThreadPool.hxx>
#include <Standard_Failure.hxx>

// A single candidate. Never reuse a triangulation (or attach one to the
// authoritative shape), even when retrying with a smaller deflection.
Data meshSample(const TopoDS_Shape &src, const Data &args,
                std::atomic<size_t> *remaining, bool indexed) {
  check((args.size() == 5 || args.size() == 6) && std::isfinite(args[0]) && args[0] > 0 &&
            args[1] > 0 && args[1] <= 180 && args[2] > 0 && args[2] <= 180 &&
            args[3] >= 1 && args[3] <= 4294967295. && std::floor(args[3]) == args[3] &&
            (args[4] == 0 || args[4] == 1), "invalid mesh settings");
  const bool shading = args[4] != 0;
  const auto limit = size_t(args[3]);
  constexpr double radians = 3.14159265358979323846 / 180.;
  IMeshTools_Parameters params;
  // Never nest parallel modes: batch requests pass exactly five options.
  // Only initialize the process-local pool from the serial dispatch thread.
  if (args.size()==6 && args[5]>1 && args[5]<=256) {
    TopExp_Explorer it(src,TopAbs_FACE);
    int faces=0;
    for (;it.More() && faces<16;it.Next()) ++faces;
    if (faces==16) {
      const auto pool=OSD_ThreadPool::DefaultPool(int(args[5]));
      params.InParallel=OSD_Parallel::ToUseOcctThreads() &&
          pool->NbDefaultThreadsToLaunch()<=int(args[5]);
    }
  }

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
  // A few large parts can consume the unused slots of small neighbours.
  // Claim the space before allocating the output and its bridge copies.
  if (remaining) {
    auto available = remaining->load();
    do {
      check(count <= available, Status::Budget, "mesh batch reservation exceeded");
    } while (!remaining->compare_exchange_weak(available, available - count));
  }
  try {
    BRepLib::UpdateDeflection(copy);
  } catch (const Standard_Failure &) {
    measured = false;
  }

  // Legacy: three corner records per triangle. Indexed: one XYZ[+normal]
  // record per face-local node and a trailing array of zero-based indices.
  // Never weld across faces or share a flat fallback across corners.
  const size_t stride = shading ? 6 : 3;
  Data out(indexed ? 4 : 3, 0.);
  out.reserve(out.size() + count * stride * (indexed ? 1 : 3));
  std::vector<size_t> slots, corners;
  if (indexed)
    corners.reserve(count * 3);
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
    if (indexed)
      slots.assign(size_t(tri->NbNodes()) + 1, 0);
    const auto start = out[2];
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
        gp_Vec n(0., 0., 0.);
        if (normals) {
          NCollection_Vec3<float> raw;
          tri->Normal(ids[k], raw);
          n = gp_Vec(raw.x(), raw.y(), raw.z()).Transformed(tr);
          if (reversed)
            n.Reverse();
        }
        bool reusable = true;
        if (shading) {
          const double len = n.Magnitude();
          if (std::isfinite(len) && len > 1.e-12 && n.Dot(flat) > 0.) {
            n /= len;
          } else {
            n = flat;
            reusable = false;
            ++out[1];
          }
        }
        if (indexed) {
          auto &slot = slots.at(ids[k]);
          if (reusable && slot) {
            corners.push_back(slot - 1);
            continue;
          }
          const size_t vertex = (out.size() - 4) / stride;
          if (reusable)
            slot = vertex + 1;
          corners.push_back(vertex);
        }
        out.insert(out.end(), {p.X(), p.Y(), p.Z()});
        if (shading)
          out.insert(out.end(), {n.X(), n.Y(), n.Z()});
      }
      ++out[2];
    }
    check(out[2] > start, "degenerate mesh face");
  }
  if (indexed) {
    out[3] = double((out.size() - 4) / stride);
    out.reserve(out.size() + corners.size());
    for (const auto index : corners)
      out.push_back(double(index));
  }
  if (!measured)
    out[0] = -1.;
  return out;
}
