#include "internal.hxx"
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepLib.hxx>
#include <BRepLib_ToolTriangulatedShape.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <OSD_Parallel.hxx>
#include <OSD_ThreadPool.hxx>
#include <Standard_Failure.hxx>
#include "mesh_band.hxx"
#include "mesh_edges.hxx"
#include "mesh_local.hxx"
#include "mesh_order.hxx"
#include <map>

// A single candidate. Never reuse a triangulation (or attach one to the
// authoritative shape), even when retrying with a smaller deflection.
Data meshSample(const TopoDS_Shape &src, const Data &args, std::atomic<size_t> *remaining,
                bool indexed, unsigned recovery) {
  check((args.size() == 5 || args.size() == 6) && std::isfinite(args[0]) && args[0] > 0 &&
            args[1] > 0 && args[1] <= 180 && args[2] > 0 && args[2] <= 180 && args[3] >= 1 &&
            args[3] <= 4294967295. && std::floor(args[3]) == args[3] &&
            (args[4] == 0 || args[4] == 1),
        "invalid mesh settings");
  const bool ordered = recovery >= 7;
  const auto hint = ordered ? recovery - 7 : 0;
  if (ordered)
    recovery = 0;
  const bool detailed = recovery >= 4;
  const bool retry = recovery != 0 && recovery != 6;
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
  if (retry) {
    params.MeshAlgo = (recovery == 1 || recovery == 4) ? IMeshTools_MeshAlgoType_Delabella
                                                       : IMeshTools_MeshAlgoType_Watson;
    params.AdjustMinSize = true;
    params.ForceFaceDeflection = true;
    params.ControlSurfaceDeflection = true;
    params.DeflectionInterior = args[0] * 0.5;
    params.MinSize = args[0] * 0.01;
  }
  auto copy = BRepBuilderAPI_Copy(src, true, false).Shape();
  BRepMesh_IncrementalMesh build;
  build.SetShape(copy);
  build.ChangeParameters() = params;
  size_t edgeSamples = 0;
  if (retry) {
    occ::handle<RecoveryContext> context = new RecoveryContext(params.MeshAlgo);
    build.Perform(context);
    edgeSamples = context->inserted();
  } else if (ordered) {
    occ::handle<OrderedContext> context = new OrderedContext(params.MeshAlgo, hint);
    build.Perform(context);
    if (build.IsDone() && context->missing && context->missing <= 50000 &&
        !(build.GetStatusFlags() & IMeshData_UserBreak))
      return {-7., double(context->missing), double(context->skipped)};
  } else {
    build.Perform();
  }
  check(build.IsDone(), "mesh failed");

  std::map<int, double> bands;
  if (retry) {
    int ordinal = 0;
    size_t room = limit;
    for (TopExp_Explorer it(copy, TopAbs_FACE); it.More(); it.Next()) {
      ++ordinal;
      const auto &face = TopoDS::Face(it.Current());
      TopLoc_Location loc;
      auto tri = BRep_Tool::Triangulation(face, loc);
      if (!tri.IsNull() && tri->NbTriangles() > 0)
        continue;
      try {
        const double bound = meshPeriodicBand(face, room, 0.05);
        if (bound >= 0) {
          bands[ordinal] = bound;
          room -= BRep_Tool::Triangulation(face, loc)->NbTriangles();
        }
      } catch (const Standard_Failure &) { /* retain unresolved face */
      }
    }
  }
  size_t count = 0, faceCount = 0, affected = 0;
  bool complete = true;
  bool measured = true;
  bool postprocessed = (ordered || detailed) && bands.empty();
  for (TopExp_Explorer it(copy, TopAbs_FACE); it.More(); it.Next()) {
    const auto &face = TopoDS::Face(it.Current());
    TopLoc_Location loc;
    ++faceCount;
    const auto &tri = BRep_Tool::Triangulation(face, loc);
    if (tri.IsNull() || tri->NbTriangles() == 0) {
      complete = false;
      check(recovery != 0, "unmeshed face");
      continue;
    }
    count += tri->NbTriangles();
    check(count <= limit, Status::Budget, "mesh triangle budget exceeded");
    postprocessed &= !tri->Parameters().IsNull();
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
    // On these fresh copies OCCT's postprocessor sets Parameters only
    // AFTER calling this same estimator. Never reuse an imported estimate.
    if (!postprocessed)
      BRepLib::UpdateDeflection(copy);
  } catch (const Standard_Failure &) {
    measured = false;
  }

  if (detailed && measured && complete) {
    for (TopExp_Explorer it(copy, TopAbs_FACE); it.More(); it.Next()) {
      TopLoc_Location loc;
      const auto &tri = BRep_Tool::Triangulation(TopoDS::Face(it.Current()), loc);
      if (tri->Deflection() > .05)
        ++affected;
    }
  }
  Data details;
  double analysisMs = 0;
  // Legacy: three corner records per triangle. Indexed: one XYZ[+normal]
  // record per face-local node and a trailing array of zero-based indices.
  // Never weld across faces or share a flat fallback across corners.
  const size_t stride = shading ? 6 : 3;
  Data out(indexed ? 4 : 3, 0.);
  out.reserve(out.size() + count * stride * (indexed ? 1 : 3));
  // Recovery is a display-only ABI. Every face gets a row, including failed
  // and all-degenerate ones. Never splice different triangulations or change
  // the copied shape's tolerances, seams, edges or trims.
  Data faces;
  std::vector<size_t> slots, corners;
  if (indexed)
    corners.reserve(count * 3);
  for (TopExp_Explorer it(copy, TopAbs_FACE); it.More(); it.Next()) {
    const auto &face = TopoDS::Face(it.Current());
    TopLoc_Location loc;
    auto tri = BRep_Tool::Triangulation(face, loc);
    Evidence evidence;
    if (detailed && (tri.IsNull() || tri->NbTriangles() == 0 || tri->Deflection() > .05)) {
      using Clock = std::chrono::steady_clock;
      auto start = Clock::now();
      if (tri.IsNull() || tri->NbTriangles() == 0) {
        evidence.kind = missingReason(face);
      } else {
        try {
          if (!analyze(face, loc, tri, evidence)) {
            evidence.kind = 9;
            evidence.fallback = 1;
          } else if (!complete || !measured || affected * 100 > faceCount * 35)
            evidence.fallback = 2;
          else if (evidence.residual > .05 || bands.count(int(faces.size() / 8 + 1)))
            evidence.fallback = 3;
          else if (count + 2 > limit)
            evidence.fallback = 4;
          else {
            auto next = evidence;
            const auto improved = refineInterior(face, loc, tri, limit - count, .05, next);
            if (next.rounds && next.parametric <= .05 && next.spatial <= .05 &&
                improved->Deflection() <= .05 && improved->Deflection() < tri->Deflection()) {
              count += improved->NbTriangles() - tri->NbTriangles();
              tri = improved;
              evidence = next;
            } else
              evidence.fallback = 5;
          }
        } catch (const Standard_Failure &) {
          evidence.fallback = 6;
        }
      }
      analysisMs += std::chrono::duration<double, std::milli>(Clock::now() - start).count();
    }
    if (detailed)
      evidence.write(details);
    size_t row = faces.size();
    if (recovery) {
      int type = GeomAbs_OtherSurface;
      try {
        if (BRep_Tool::IsGeometric(face))
          type = BRepAdaptor_Surface(face).GetType();
      } catch (const Standard_Failure &) { /* type metadata only */
      }
      faces.insert(faces.end(), {double(type), double(face.Orientation()),
                                 double(face.NbChildren()), 0., 0., 0., 0., -1.});
      if (tri.IsNull() || tri->NbTriangles() == 0)
        continue;
      faces[row + 3] = tri->HasUVNodes() ? 1. : 0.;
      faces[row + 4] = double(tri->NbTriangles());
    }
    const auto fallbackStart = out[1];
    const auto &tr = loc.Transformation();
    double d = tri->Deflection();
    if (recovery) {
      const auto found = bands.find(int(row / 8 + 1));
      if (found != bands.end())
        d = std::max(d, found->second);
    }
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
      for (int k = 0; k < 3; ++k) {
        check(ids[k] >= 1 && ids[k] <= tri->NbNodes(), "invalid mesh node index");
        points[k] = tri->Node(ids[k]).Transformed(tr);
      }
      gp_Vec flat = gp_Vec(points[0], points[1]).Crossed(gp_Vec(points[0], points[2]));
      // Parametric poles may be represented by two coincident UV boundary nodes.
      // Fused multiply-add can leave a residual even for identical vectors.
      if (points[0].IsEqual(points[1], 0.) || points[1].IsEqual(points[2], 0.) ||
          points[2].IsEqual(points[0], 0.) || flat.SquareMagnitude() == 0.)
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
    if (recovery) {
      faces[row + 5] = out[2] - start;
      if (detailed && out[2] == start) details[details.size()-4] = missingReason(face);
      faces[row + 6] = out[1] - fallbackStart;
      if (std::isfinite(d) && d >= 0 && tri->HasUVNodes())
        faces[row + 7] = d;
    } else {
      check(out[2] > start, "degenerate mesh face");
    }
  }
  if (indexed) {
    out[3] = double((out.size() - 4) / stride);
    out.reserve(out.size() + corners.size());
    for (const auto index : corners)
      out.push_back(double(index));
  }
  if (!measured)
    out[0] = -1.;
  if (recovery) {
    out.insert(out.end(), faces.begin(), faces.end());
    out.push_back(double(edgeSamples));
    out.push_back(double(bands.size()));
    out.push_back(double(build.GetStatusFlags()));
    out.push_back(double(faces.size() / 8));
  }
  if (detailed) {
    out.insert(out.end(), details.begin(), details.end());
    out.insert(out.end(), {analysisMs, double(faceCount), -4.});
  }
  return out;
}
