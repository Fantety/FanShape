#include "internal.hxx"
#include <BRepBndLib.hxx>
#include <Bnd_Box.hxx>
#include <future>
#include <numeric>
#include <atomic>
#include <BinTools.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass_FaceClassifier.hxx>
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
#include <GC_MakeArcOfCircle.hxx>
#include <GProp_GProps.hxx>
#include <NCollection_List.hxx>
#include <Quantity_Color.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <TDataStd_Name.hxx>
#include <TDocStd_Document.hxx>
#include <XCAFDoc_ColorTool.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <unordered_map>
#include <tuple>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Circ.hxx>
#include <gp_Elips.hxx>
#include <ElCLib.hxx>
#include <cmath>

#include <memory>
#include <OSD_Parallel.hxx>
#include <OSD_ThreadPool.hxx>
#include <map>
#include <sstream>
// Distinct solids in a compsolid can still share a face/edge/vertex. Don't
// run validators concurrently on such topology. Stop indexing and fall back
// to serial validation for very large or excessively deep subgraphs.
static bool independentTopology(const TopoDS_Shape &s, size_t owner,
                                std::unordered_map<const TopoDS_TShape *, size_t> &seen,
                                std::vector<size_t> &parents, int depth = 0) {
  if (depth > 32 || seen.size() >= 65536) return false;
  const auto [it, fresh] = seen.emplace(s.TShape().get(), owner);
  if (!fresh) {
    auto root = [&](size_t i) {
      while (parents[i] != i)
        i = parents[i];
      return i;
    };
    const size_t a = root(owner), b = root(it->second);
    parents[std::max(a, b)] = std::min(a, b);
    return true;
  }
  for (TopoDS_Iterator child(s, false, false); child.More(); child.Next()) {
    if (!independentTopology(child.Value(), owner, seen, parents, depth + 1))
      return false;
  }
  return true;
}

// Only carry surviving descendants. Never persist a positional edge index.
Shape history(BRepBuilderAPI_MakeShape &op, const Shape &src, unsigned tag,
              const Shape *tool) {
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
void requireBoolean(const BRepAlgoAPI_Algo &op, Shape *result) {
  if (op.IsDone() && !op.HasErrors() && !op.HasWarnings())
    return;
  std::ostringstream messages;
  op.DumpErrors(messages);
  op.DumpWarnings(messages);
  if (result && op.IsDone() && !op.HasErrors()) {
    result->warning = messages.str();
    return;
  }
  throw BridgeError(Status::Boolean, messages.str());
}

// Extrema may pick a trim vertex a few ulps from a coincident cylinder.
// Do not round a positive gap to zero. Require the SAME supporting cylinder
// (exact cardinal axis, transverse coordinates and radius), plus a point
// strictly inside BOTH trimmed faces. Failure leaves the original distance.
static bool sharedCylinder(const TopoDS_Shape &left, const TopoDS_Shape &right,
                           double gap, const Policy &policy, gp_Pnt &witness) {
  if (!(gap > 0. && gap <= policy.length))
    return false;
  auto coincident = [](const gp_Cylinder &a, const gp_Cylinder &b) {
    if (a.Radius() != b.Radius())
      return false;
    int transverse = 0;
    for (int i = 1; i <= 3; ++i) {
      if (a.Axis().Direction().Coord(i) == 0. &&
          b.Axis().Direction().Coord(i) == 0. &&
          a.Location().Coord(i) == b.Location().Coord(i))
        ++transverse;
    }
    return transverse == 2;
  };
  auto sample = [&](const TopoDS_Face &face, const TopoDS_Face &other) {
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    BRepAdaptor_Surface surface(face);
    const auto p = surface.Value((u0 + u1) * .5, (v0 + v1) * .5);
    if (BRepClass_FaceClassifier(face, p, policy.length).State() != TopAbs_IN ||
        BRepClass_FaceClassifier(other, p, policy.length).State() != TopAbs_IN)
      return false;
    witness = p;
    return true;
  };
  try {
    int budget = 4096;
    for (TopExp_Explorer a(left, TopAbs_FACE); a.More(); a.Next()) {
      if (--budget < 0)
        return false;
      const auto &f = TopoDS::Face(a.Current());
      const BRepAdaptor_Surface x(f);
      if (x.GetType() != GeomAbs_Cylinder)
        continue;
      for (TopExp_Explorer b(right, TopAbs_FACE); b.More(); b.Next()) {
        if (--budget < 0)
          return false;
        const auto &g = TopoDS::Face(b.Current());
        const BRepAdaptor_Surface y(g);
        if (y.GetType() == GeomAbs_Cylinder && coincident(x.Cylinder(), y.Cylinder()) &&
            (sample(f, g) || sample(g, f)))
          return true;
      }
    }
  } catch (const Standard_Failure &) {
    // Optional evidence only. Keep unresolved results unresolved.
  }
  return false;
}

void dispatch(Reply *res, Operation op, const Shape *const *input, size_t n,
              const double *values, size_t count, const char *path,
              unsigned tag, const Policy &policy, bool detailed) {
  if (op == Operation::drop_shape) {
    delete input[0];
    return;
  }
  if (op == Operation::drop_data) {
    delete[] values;
    return;
  }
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
  if (detailed && (op == Operation::extrude || op == Operation::revolve)) {
    auto &profile = shape(0).body;
    check(profile.ShapeType() == TopAbs_FACE &&
              BRepAdaptor_Surface(TopoDS::Face(profile)).GetType() ==
                  GeomAbs_Plane,
          Status::Feature, "expected planar region");
  }
  if (op == Operation::verify_entry)
    check(detailed && n == 2 && count == 6, Status::Feature,
          "verify_entry expects a tool, stock and oriented plane");
  if (detailed && (op == Operation::add || op == Operation::cut ||
                   op == Operation::intersect || op == Operation::verify_entry)) {
    for (size_t i = 0; i < 2; ++i) {
      auto &body = shape(i).body;
      auto solids = indexOf(body, TopAbs_SOLID);
      check(!solids.IsEmpty(), Status::Topology,
            op == Operation::verify_entry ? "entry requires solid operands"
                                          : "boolean requires solid operands");
      if (body.ShapeType() != TopAbs_SOLID)
        validateTopology(body, solids.Extent());
    }
  }
  auto &s = result.body;
  if (op == Operation::worker_pool) {
    // The isolated process calls this once before any concurrent work. Do not
    // mutate OCCT's scheduler from a reader or a library client's kernel.
    check(n == 0 && count == 1 && v(0) >= 1 && v(0) <= 256, "bad pool size");
    OSD_Parallel::SetUseOcctThreads(true);
    const auto pool = OSD_ThreadPool::DefaultPool(int(v(0)));
    pool->SetNbDefaultThreadsToLaunch(std::min(pool->NbThreads(), int(v(0))));
    return;
  }
  if (op == Operation::box)
    s = BRepPrimAPI_MakeBox(gp_Pnt(-v(0) / 2, -v(1) / 2, -v(2) / 2), v(0), v(1),
                            v(2))
            .Shape();
  else if (op == Operation::cyl)
    s = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(0, 0, -v(1) / 2), gp::DZ()),
                                 v(0), v(1))
            .Shape();
  else if (op == Operation::cone)
    s = BRepPrimAPI_MakeCone(gp_Ax2(gp_Pnt(0, 0, -v(2) / 2), gp::DZ()), v(0),
                             v(1), v(2))
            .Shape();
  else if (op == Operation::sphere)
    s = BRepPrimAPI_MakeSphere(v(0)).Shape();
  else if (op == Operation::torus)
    s = BRepPrimAPI_MakeTorus(v(0), v(1)).Shape();
  else if (op == Operation::spline_profile)
    s = splineProfile(args, policy);
  else if (op == Operation::function_surface)
    s = functionSurface(args, policy);
  else if (op == Operation::circle) {
    BRepBuilderAPI_MakeWire wire(
        BRepBuilderAPI_MakeEdge(gp_Circ(gp::XOY(), v(0))).Edge());
    s = BRepBuilderAPI_MakeFace(wire.Wire()).Shape();
  } else if (op == Operation::profile || op == Operation::conic_profile) {
    const bool conics = op == Operation::conic_profile;
    BRepBuilderAPI_MakeWire wire;
    gp_Pnt start = point(0), last = start;
    for (size_t i = 3; i < count;) {
      const auto kind = v(i++);
      if (conics && kind == 4.) {
        // Preserve the design axis and radius shared with the mating cylinder.
        // A three-point refit can separate coincident surfaces by several ulps.
        const gp_Pnt center(v(i), v(i + 1), 0.);
        const double radius = v(i + 2), first = v(i + 3), sweep = v(i + 4);
        i += 5;
        check(radius > policy.fuzzy && sweep > 0 && sweep < 2 * std::acos(-1.),
              "invalid circular interval");
        const gp_Circ circle(gp_Ax2(center, gp::DZ()), radius);
        check(last.Distance(ElCLib::Value(first, circle)) <= policy.length,
              "disconnected circular segment");
        BRepBuilderAPI_MakeEdge edge(circle, first, first + sweep);
        check(edge.IsDone(), "invalid circular edge");
        wire.Add(edge.Edge());
        check(wire.IsDone(), "disconnected circular arc");
        last = ElCLib::Value(first + sweep, circle);
        continue;
      }
      if (conics && kind == 2.) {
        // Increasing OCCT parameters with a flipped normal preserve clockwise
        // traversal, even for major arcs and arcs crossing the periodic seam.
        const gp_Pnt center(v(i), v(i + 1), 0.);
        const double major = v(i + 2), minor = v(i + 3), theta = v(i + 4);
        const double startParam = v(i + 5), sweep = v(i + 6);
        i += 7;
        check(major >= minor && minor > policy.fuzzy && std::abs(sweep) > 0 &&
                  std::abs(sweep) <= 2 * std::acos(-1.), "invalid ellipse");
        const double sign = sweep < 0 ? -1. : 1.;
        const gp_Ax2 axes(center, gp_Dir(0, 0, sign),
                           gp_Dir(std::cos(theta), std::sin(theta), 0));
        const gp_Elips ellipse(axes, major, minor);
        const double first = sign * startParam, end = first + std::abs(sweep);
        check(last.Distance(ElCLib::Value(first, ellipse)) <= policy.length,
              "disconnected elliptic segment");
        BRepBuilderAPI_MakeEdge edge(ellipse, first, end);
        check(edge.IsDone(), "invalid elliptic interval");
        wire.Add(edge.Edge());
        check(wire.IsDone(), "disconnected elliptic arc");
        last = ElCLib::Value(end, ellipse);
        continue;
      }
      check(!conics || kind == 0. || kind == 1., "unknown conic segment");
      bool arc = kind != 0;
      gp_Pnt next = point(i);
      i += 3;
      if (arc) {
        auto end = point(i);
        i += 3;
        wire.Add(
            BRepBuilderAPI_MakeEdge(GC_MakeArcOfCircle(last, next, end).Value())
                .Edge());
        next = end;
      } else
        wire.Add(BRepBuilderAPI_MakeEdge(last, next).Edge());
      check(!conics || wire.IsDone(), "disconnected conic profile");
      last = next;
    }
    if (conics)
      check(start.Distance(last) <= policy.length, "open conic profile");
    else if (start.Distance(last) > policy.fuzzy)
      wire.Add(BRepBuilderAPI_MakeEdge(last, start).Edge());
    s = BRepBuilderAPI_MakeFace(wire.Wire(), true).Shape();
    check(BRepCheck_Analyzer(s).IsValid(), "invalid profile");
  } else if (op == Operation::clearance_prisms) {
    check(n >= 1 && n <= 65, Status::Budget, "expected stock and up to 64 protected profiles");
    std::vector<TopoDS_Face> keep;
    for (size_t i = 1; i < n; ++i)
      keep.push_back(sectionFace(shape(i).body));
    s = clearancePrisms(shape(0).body, keep, args, policy);
  } else if (op == Operation::shell) {
    check(n == 1, Status::Feature, "shell expects one operand");
    result = shellSolid(shape(0), args, tag, policy);
  } else if (op == Operation::nesting || op == Operation::perforate ||
             op == Operation::loft || op == Operation::loft_regions ||
             op == Operation::guided_sweep) {
    std::vector<TopoDS_Face> faces;
    for (size_t i = 0; i < n; ++i)
      faces.push_back(sectionFace(shape(i).body));
    if (op == Operation::nesting)
      data = nesting(faces, policy);
    else if (op == Operation::perforate)
      s = perforate(faces, policy);
    else if (op == Operation::guided_sweep)
      s = guidedSweep(faces, args, policy);
    else if (op == Operation::loft_regions)
      s = loftRegions(faces, v(0) != 0, v(1), policy);
    else
      s = loftSolid(faces, v(0) != 0, policy);
  } else if (op == Operation::sweep) {
    s = sweepSolid(sectionFace(shape(0).body), args, policy);
  } else if (op == Operation::faces) {
    data = faceInfo(shape(0).body, policy);
  } else if (op == Operation::ellipse_info) {
    data = ellipseInfo(shape(0).body, policy);
  } else if (op == Operation::topology) {
    data = topology(shape(0).body, policy);
  } else if (op == Operation::extrude)
    s = BRepPrimAPI_MakePrism(shape(0).body, gp_Vec(v(0), v(1), v(2))).Shape();
  else if (op == Operation::revolve)
    s = BRepPrimAPI_MakeRevol(shape(0).body, gp_Ax1(gp::Origin(), axis(0)),
                              v(3))
            .Shape();
  else if (op == Operation::compound) {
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
  } else if (op == Operation::add || op == Operation::cut ||
             op == Operation::intersect) {
    std::unique_ptr<BRepAlgoAPI_BooleanOperation> b;
    if (op == Operation::cut)
      b = std::make_unique<BRepAlgoAPI_Cut>();
    else if (op == Operation::add)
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
  } else if (op == Operation::fillet || op == Operation::chamfer) {
    auto &src = shape(0);
    auto list = indexOf(src.body, TopAbs_EDGE);
    check(count > 1, "no selected edges");
    auto edge = [&](int i) {
      double j = v(i);
      check(j >= 1 && j <= list.Extent(), "invalid edge");
      return TopoDS::Edge(list(int(j)));
    };
    if (op == Operation::fillet) {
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
  } else if (op == Operation::place) {
    check(detailed && n == 1 && count == 12, Status::Feature,
          "place expects one shape and a rigid frame");
    gp_Trsf t;
    t.SetValues(v(3), v(6), v(9), v(0), v(4), v(7), v(10), v(1), v(5), v(8),
                v(11), v(2));
    check(!t.IsNegative() && std::abs(t.ScaleFactor() - 1) < 1e-12,
          Status::Feature, "invalid rigid transform");
    // A distinct location per occurrence, including coincident instances.
    // Use the same location datum for tags so IsSame still finds each edge.
    const TopLoc_Location location(t);
    result = shape(0);
    result.strictMembers.reset(); // the imported index uses the original locations
    result.body.Move(location);
    for (auto &entry : result.tags)
      entry.first.Move(location);
  } else if (op == Operation::move || op == Operation::rotate ||
             op == Operation::mirror) {
    gp_Trsf t;
    if (op == Operation::move)
      t.SetTranslation(gp_Vec(v(0), v(1), v(2)));
    else if (op == Operation::rotate && count == 13) {
      // Explicit Cartesian quarter turn (axis, radians, U, V, N). Avoid a
      // quaternion round-trip moving coincident planes a few ulps apart.
      t.SetValues(v(4), v(7), v(10), 0, v(5), v(8), v(11), 0, v(6), v(9),
                  v(12), 0);
      check(!t.IsNegative() && t.ScaleFactor() == 1., Status::Feature,
            "invalid cardinal rotation");
    } else if (op == Operation::rotate)
      t.SetRotation(gp_Ax1(gp::Origin(), axis(0)), v(3));
    else
      t.SetMirror(gp_Ax2(gp::Origin(), axis(0)));
    BRepBuilderAPI_Transform tr(shape(0).body, t, true);
    result = history(tr, shape(0), 0);
  } else if (op == Operation::recovery_mesh) {
    check(n == 1 && count == 5 && (tag == 1 || tag == 2 || (tag >= 4 && tag <= 6)), "invalid recovery pass");
    data = meshSample(shape(0).body, args, nullptr, true, tag);
  } else if (op == Operation::mesh_local) {
    // Only const catalog access is permitted by the scoped Rust view. The
    // member wrapper and all OCCT meshing state are local to this worker.
    check(n == 1 && count == 6, "expected a catalog member and mesh settings");
    Shape local;
    const auto metadata = referenceMember(shape(0), v(0), local, true);
    check(metadata.at(13) == 1., Status::Budget, "member exceeds topology budget");
    check(tag <= 2 || (tag >= 4 && tag <= 50007), "invalid display pass");
    data = meshSample(local.body, Data(args.begin() + 1, args.end()), nullptr, true, tag);
  } else if (op == Operation::mesh_pair) {
    // A single spline patch has no face-level parallelism. The two independent
    // copies have separate, caller-reserved limits and no nested OCCT pool.
    check(n == 1 && count == 10, "expected two mesh policies");
    TopExp_Explorer faces(shape(0).body, TopAbs_FACE);
    if (!faces.More())
      return;
    BRepAdaptor_Surface surface(TopoDS::Face(faces.Current()));
    faces.Next();
    if (faces.More() || surface.GetType() != GeomAbs_BSplineSurface ||
        double(surface.NbUKnots()) * surface.NbVKnots() < 256.)
      return;
    auto pass = [&](size_t offset) {
      Data settings(args.begin() + offset, args.begin() + offset + 5);
      return meshSample(shape(0).body, settings, nullptr, true);
    };
    auto second = std::async(std::launch::async, pass, 5);
    auto first = pass(0);
    auto next = second.get();
    data.reserve(1 + first.size() + next.size());
    data.push_back(double(first.size()));
    data.insert(data.end(), first.begin(), first.end());
    data.insert(data.end(), next.begin(), next.end());
  } else if (op == Operation::check_many || op == Operation::measure_many ||
             op == Operation::mesh_many || op == Operation::symmetry_many ||
             op == Operation::intersection_many || op == Operation::interference_many) {
    // Keep Rust handles on the owning thread. Only worker-local algorithm
    // objects operate on the independent inputs. No nested mesher pool.
    const bool pairs = op == Operation::interference_many;
    check(!pairs || n % 2 == 0, "expected pairs of solids");
    const size_t items = pairs ? n / 2 : op == Operation::intersection_many ? n - 1 : n;
    const bool indexed = op == Operation::mesh_many && count == 7 && v(6) == 2.;
    const size_t expected = op == Operation::symmetry_many ? 1 + 12 * n :
                            op == Operation::mesh_many ? (indexed ? 7 : 6) : 1;
    check(n && items && n <= 256 && count == expected && v(0) >= 1 &&
          v(0) <= 256 && v(0) == std::floor(v(0)), "invalid batch");
    size_t jobs = std::min(items, size_t(v(0)));
    const bool checked = op == Operation::check_many;
    std::vector<size_t> parents(items);
    std::iota(parents.begin(), parents.end(), size_t(0));
    if ((checked || op == Operation::measure_many) && jobs > 1) {
      std::unordered_map<const TopoDS_TShape *, size_t> seen;
      for (size_t i = 0; i < items; ++i) {
        if (!independentTopology(shape(i).body, i, seen, parents)) {
          jobs = 1;
          break;
        }
      }
    }
    std::vector<std::vector<size_t>> groups;
    std::vector<size_t> slot(items, items);
    for (size_t i = 0; i < items; ++i) {
      size_t root = i;
      while (parents[root] != root)
        root = parents[root];
      if (slot[root] == items) {
        slot[root] = groups.size();
        groups.emplace_back();
      }
      groups[slot[root]].push_back(i);
    }
    jobs = std::min(jobs, groups.size());
    // Large spline intersections benefit more from a single bounded OCCT
    // pool than from competing outer tasks. Never nest the two schedulers.
    if (checked && jobs > 1 && items <= 16) {
      for (size_t i = 0; i < items && jobs > 1; ++i) {
        bool spline;
        int faces;
        if (!checkComplexity(shape(i).body, spline, faces) || spline)
          jobs = 1;
      }
    }
    const int innerThreads = jobs == 1 ? int(args[0]) : 1;
    Data settings(args.begin() + 1, args.end() - (indexed ? 1 : 0));
    std::atomic<size_t> remaining{0};
    if (op == Operation::mesh_many) {
      check(settings[3] >= 1 && settings[3] <= 4294967295. &&
            settings[3] == std::floor(settings[3]), "invalid batch limit");
      settings[3] = std::min(4294967295., settings[3] * double(items));
      remaining.store(size_t(settings[3]));
    }
    std::vector<Data> rows(items);
    std::atomic<size_t> cursor{0};
    auto run = [&] {
      for (size_t g; (g = cursor.fetch_add(1)) < groups.size();)
        for (size_t i : groups[g]) {
          if (checked) {
            rows[i] = checkRow(shape(i).body, policy, (tag & 2) != 0, (tag & 1) != 0, innerThreads);
            continue;
          }
          try {
            if (pairs) {
              // Keep adjacent pairs isolated even when they share an operand.
              // Identity-sensitive pairs go through the ordinary serial path.
              const auto &left = shape(2 * i).body;
              const auto &right = shape(2 * i + 1).body;
              if (left.IsSame(right))
                continue;
              const auto a = BRepBuilderAPI_Copy(left, true, false).Shape();
              const auto b = BRepBuilderAPI_Copy(right, true, false).Shape();
              BRepExtrema_DistShapeShape distance(a, b);
              if (!distance.IsDone())
                continue;
              const auto common = overlayQuery(Operation::overlap, a, b, {}, policy, true);
              if (common.size() == 2) {
                gp_Pnt witness;
                const double gap = distance.Value();
                rows[i] = {sharedCylinder(a, b, gap, policy, witness) ? 0. : gap,
                           common[0], common[1]};
              }
            } else if (op == Operation::symmetry_many) {
              Data matrix(settings.begin() + 12 * i, settings.begin() + 12 * (i + 1));
              matrix.push_back(0.);
              const auto copy = BRepBuilderAPI_Copy(shape(i).body, true, false).Shape();
              rows[i] = equivalent(copy, matrix, policy);
            } else if (op == Operation::intersection_many) {
              // Reuse the ordinary operation, including topology, warning and
              // fuzzy-value handling. The stock is private to this task.
              Shape stock{BRepBuilderAPI_Copy(shape(0).body, true, false).Shape()};
              Shape tool{BRepBuilderAPI_Copy(shape(i + 1).body, true, false).Shape()};
              const Shape *operands[] = {&stock, &tool};
              Reply reply{};
              dispatch(&reply, Operation::intersect, operands, 2, nullptr, 0, nullptr, 0, policy,
                       true);
              std::unique_ptr<Shape> overlap(reply.shape);
              if (overlap)
                rows[i] = summary(overlap->body, false, policy, true);
            } else if (op == Operation::measure_many) {
              rows[i] = summary(shape(i).body, true, policy, true, tag == 1);
            } else {
              rows[i] = meshSample(shape(i).body, settings, &remaining, indexed);
            }
          } catch (const Standard_Failure &) {
            // Re-run only this item on the caller thread for the original
            // typed diagnostic. Do not fail an unrelated earlier item.
          } catch (const BridgeError &error) {
            if (op == Operation::mesh_many && error.status == Status::Budget)
              rows[i] = {-1.};
            else if (op == Operation::mesh_many && std::string(error.what()) == "unmeshed face")
              rows[i] = {-2.};
          }
        }
    };
    std::vector<std::future<void>> workers;
    for (size_t i=1;i<jobs;++i)
      workers.push_back(std::async(std::launch::async,run));
    run();
    for (auto &task:workers) task.get();
    size_t total=n;
    for (auto &row:rows) total+=row.size();
    data.reserve(total);
    for (auto &row:rows) {
      data.push_back(double(row.size()));
      data.insert(data.end(),row.begin(),row.end());
    }
  } else if (op == Operation::reference_bounds) {
    Bnd_Box box;
    BRepBndLib::AddOptimal(shape(0).body, box, false, false);
    check(!box.IsVoid() && !box.IsOpen(), "no finite member bounds");
    double x,y,z,u,v,w;
    box.Get(x,y,z,u,v,w);
    data={x,y,z,u,v,w};
  } else if (op == Operation::exact_bounds) {
    data = exactBounds(shape(0).body, policy);
  } else if (op == Operation::product_tree) {
    check(path, "missing STEP source");
    data = productTree(path);
  } else if (op == Operation::binary_write) {
    check(path && n == 1 && count <= 1, "invalid binary write");
    Shape local;
    if (count == 1) {
      const auto metadata = referenceMember(shape(0), v(0), local, true);
      check(metadata.at(13) == 1., Status::Budget, "member exceeds topology budget");
    }
    check(BinTools::Write(count == 1 ? local.body : shape(0).body, path),
          "binary shape write failed");
  } else if (op == Operation::binary_read) {
    check(path && BinTools::Read(result.body, path) && !result.body.IsNull(), "binary shape read failed");
  } else if (op == Operation::local_member) {
    data = referenceMember(shape(0), v(0), result, true);
  } else if (op == Operation::summary)
    data = summary(shape(0).body, v(0) != 0, policy, detailed, count==2 && v(1)==1);
  else if (op == Operation::edges)
    data = edges(shape(0), policy);
  else if (op == Operation::member) {
    const auto &members = shape(0).strictMembers;
    if (members) {
      check(v(0) >= 0 && v(0) < members->size(), Status::Topology, "invalid solid index");
      s = members->at(static_cast<size_t>(v(0)));
    } else {
      auto list = indexOf(shape(0).body, TopAbs_SOLID);
      check(v(0) >= 0 && v(0) < list.Extent(), Status::Topology, "invalid solid index");
      s = list(int(v(0)) + 1);
    }
    auto edges = indexOf(s, TopAbs_EDGE);
    for (auto &entry : shape(0).tags)
      if (edges.Contains(entry.first))
        result.tags.push_back(entry);
  } else if (op == Operation::history) {
    auto list = indexOf(shape(0).body, TopAbs_EDGE);
    for (auto &[edge, id] : shape(0).tags)
      data.insert(data.end(), {double(list.FindIndex(edge)), double(id)});
    for (unsigned id : shape(0).deleted)
      data.insert(data.end(), {0., double(id)});
  } else if (op == Operation::mesh)
    data = mesh(shape(0).body, v(0));
  else if (op == Operation::mesh_sample) {
    const bool indexed = count == 7 && v(6) == 2.;
    if (indexed)
      args.pop_back();
    data = meshSample(shape(0).body, args, nullptr, indexed);
  } else if (op == Operation::equivalent)
    data = equivalent(shape(0).body, args, policy);
  else if (op == Operation::thickness)
    data = thickness(shape(0).body, args, policy);
  else if (op == Operation::footprint || op == Operation::verify_cut ||
           op == Operation::overlap || op == Operation::verify_entry) {
    data =
        overlayQuery(op, shape(0).body, shape(1).body, args, policy, detailed);
  } else if (op == Operation::strict_catalog) {
    check(n == 1 && count == 0, "invalid strict catalog request");
    data = strictCatalog(result, shape(0));
  } else if (op == Operation::step_partition) {
    check(path && count == 2 && v(0) >= 0 && v(0) < v(1) && v(1) >= 2 && v(1) <= 3 &&
              v(0) == std::floor(v(0)) && v(1) == std::floor(v(1)),
          "invalid partition");
    data = stepPartition(result, path, int(v(0)), int(v(1)));
  } else if (op == Operation::planned_step) {
    check(path && count >= 3 && v(0) >= 0 && v(0) < v(1) && v(1) >= 2 && v(1) <= 3 &&
              v(0) == std::floor(v(0)) && v(1) == std::floor(v(1)), "invalid planned partition");
    data = stepPartition(result, path, int(v(0)), int(v(1)), &args);
  } else if (op == Operation::step_join) {
    check(input && n >= 2 && n <= 3, "invalid STEP join");
    for (size_t i = 0; i < n; ++i)
      shape(i);
    data = stepJoin(result, input, n, args);
  } else if (op == Operation::read_node) {
    check(path && !args.empty() && args.size()<=33,"invalid source path");
    data = readNode(result,path,args);
  } else if (op == Operation::read_reference) {
    check(path && (v(0) == 0 || v(0) == 1), "invalid reference file");
    data = readReference(result, path, v(0) == 1, count>=2 && v(1)==1, count==3 && v(2)==1);
  } else if (op == Operation::reference_member) {
    // Keep the original response layout for one-argument ABI callers.
    data = referenceMember(shape(0), v(0), result, false, count == 2 && v(1) == 1);
  } else if (op == Operation::path_info) {
    data = pathInfo(args, policy);
  } else if (op == Operation::distance || op == Operation::closest) {
    BRepExtrema_DistShapeShape d(shape(0).body, shape(1).body);
    check(d.IsDone(), "distance failed");
    gp_Pnt witness;
    const bool shared = sharedCylinder(shape(0).body, shape(1).body, d.Value(),
                                       policy, witness);
    data = {shared ? 0. : d.Value()};
    if (op == Operation::closest) {
      check(d.NbSolution() > 0, Status::Measurement, "no distance witness");
      const auto &a = shared ? witness : d.PointOnShape1(1);
      const auto &b = shared ? witness : d.PointOnShape2(1);
      data.insert(data.end(), {a.X(), a.Y(), a.Z(), b.X(), b.Y(), b.Z()});
    }
  } else if (op == Operation::section) {
    BRepAlgoAPI_Section sec(shape(0).body, gp_Pln(point(0), axis(3)));
    check(sec.IsDone(), "section failed");
    GProp_GProps g;
    BRepGProp::LinearProperties(sec.Shape(), g);
    data = {double(indexOf(sec.Shape(), TopAbs_EDGE).Extent()), g.Mass()};
  } else if (op == Operation::step_scene || op == Operation::step_tree) {
    // One fresh label per *occurrence*. The bodies already have their solved
    // world poses. Keep the location on the component, not the product.
    check(path && n && n <= count / 5, "invalid STEP scene");
    occ::handle<TDocStd_Document> doc = new TDocStd_Document("BinXCAF");
    const auto shapes = XCAFDoc_DocumentTool::ShapeTool(doc->Main());
    const auto colors = XCAFDoc_DocumentTool::ColorTool(doc->Main());
    const auto root = shapes->NewShape();
    TDataStd_Name::Set(root, "FanShape");
    std::map<std::string, TDF_Label> groups;
    // Reuse only the same local topology, orientation and style. The component
    // label and parent-relative transform still belong to each occurrence.
    using Product = std::tuple<const TopoDS_TShape *, TopAbs_Orientation, double, double, double>;
    std::map<Product, TDF_Label> products;
    size_t cursor = 0;
    auto integer = [&](double max) {
      const auto x = v(cursor++);
      check(x >= 0 && x <= max && x == std::floor(x), "invalid STEP style");
      return static_cast<size_t>(x);
    };
    for (size_t i = 0; i < n; ++i) {
      const double red = integer(255) / 255.;
      const double green = integer(255) / 255.;
      const double blue = integer(255) / 255.;
      const auto len = integer(count);
      check(len && len <= count - cursor, "invalid STEP label length");
      std::string name;
      for (size_t j = 0; j < len; ++j) {
        const auto ch = integer(255);
        check(ch != 0, "invalid STEP label");
        name.push_back(static_cast<char>(ch));
      }
      auto solids = indexOf(shape(i).body, TopAbs_SOLID);
      check(solids.Extent() == 1, "expected one solid per STEP component");
      const auto& body = solids.FindKey(1);
      const Product key{body.TShape().get(), body.Orientation(), red, green, blue};
      auto [product, fresh] = products.try_emplace(key);
      auto &item = product->second;
      if (fresh) {
        item = shapes->NewShape();
        BRepBuilderAPI_Copy local(body.Located(TopLoc_Location()), false, false);
        shapes->SetShape(item, local.Shape());
      }
      // Group transforms arrive in world space. XCAF components instead
      // need the local transform relative to the immediately enclosing group.
      TopLoc_Location parentWorld;
      auto parent = root;
      size_t start = 0;
      for (auto sep = name.find('/'); op == Operation::step_tree && sep != std::string::npos;
           sep = name.find('/', start)) {
        const auto prefix = name.substr(0, sep);
        check(sep > start && sep + 1 < name.size() && count - cursor >= 12,
              "invalid STEP tree path or transform");
        const auto j = cursor;
        cursor += 12;
        gp_Trsf t;
        t.SetValues(v(j+3), v(j+6), v(j+9), v(j), v(j+4), v(j+7), v(j+10),
                    v(j+1), v(j+5), v(j+8), v(j+11), v(j+2));
        check(!t.IsNegative() && std::abs(t.ScaleFactor() - 1) < 1e-12,
              "invalid STEP assembly transform");
        const TopLoc_Location world(t);
        auto found = groups.find(prefix);
        if (found == groups.end()) {
          const auto group = shapes->NewShape();
          const TCollection_ExtendedString title(name.substr(start, sep-start).c_str(), true);
          TDataStd_Name::Set(group, title);
          const auto location = parentWorld.Inverted() * world;
          TDataStd_Name::Set(shapes->AddComponent(parent, group, location), title);
          found = groups.emplace(prefix, group).first;
        }
        parentWorld = world;
        parent = found->second;
        start = sep + 1;
      }
      const TCollection_ExtendedString label(name.substr(start).c_str(), true);
      if (fresh) {
        TDataStd_Name::Set(item, label);
        colors->SetColor(item, Quantity_Color(red, green, blue, Quantity_TOC_sRGB), XCAFDoc_ColorSurf);
      }
      const auto child = shapes->AddComponent(parent, item, parentWorld.Inverted() * body.Location());
      TDataStd_Name::Set(child, label);
    }
    check(cursor == count, "unexpected STEP styles");
    shapes->UpdateAssemblies();
    STEPCAFControl_Writer writer;
    writer.SetColorMode(true);
    writer.SetNameMode(true);
    check(writer.Transfer(doc, STEPControl_AsIs), "STEP scene transfer failed");
    check(writer.Write(path) == IFSelect_RetDone, "STEP scene write failed");
  } else if (op == Operation::step) {
    STEPControl_Writer w;
    check(w.Transfer(shape(0).body, STEPControl_AsIs) == IFSelect_RetDone,
          "STEP transfer failed");
    check(w.Write(path) == IFSelect_RetDone, "STEP write failed");
  } else if (op == Operation::read_step) {
    STEPControl_Reader r;
    check(r.ReadFile(path) == IFSelect_RetDone && r.TransferRoots() > 0,
          "STEP read failed");
    s = r.OneShape();
  } else if (op == Operation::brep)
    check(BRepTools::Write(shape(0).body, path), "BREP write failed");
  else if (op == Operation::read_brep) {
    BRep_Builder b;
    check(BRepTools::Read(s, path, b), "BREP read failed");
  } else
    throw std::runtime_error("unknown bridge operation");
  if (!s.IsNull() && (op == Operation::read_step || op == Operation::read_brep ||
                      op == Operation::binary_read)) {
    const auto list = indexOf(s, TopAbs_SOLID);
    auto members = std::make_shared<std::vector<TopoDS_Shape>>();
    members->reserve(list.Extent());
    for (int i = 1; i <= list.Extent(); ++i)
      members->push_back(list(i));
    result.strictMembers = members;
  }
  if (!s.IsNull())
    res->shape = new Shape(std::move(result));
  if (!data.empty()) {
    res->data = new double[data.size()];
    res->count = data.size();
    std::copy(data.begin(), data.end(), res->data);
  }
}
