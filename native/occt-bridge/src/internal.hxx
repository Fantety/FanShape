#pragma once
#include "bridge.h"
#include <BRep_Tool.hxx>
#include <NCollection_IndexedMap.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Compound.hxx>
#include <functional>
#include <atomic>
#include <algorithm>
#include <cmath>
#include <gp_Pln.hxx>
#include <memory>
#include <set>
#include <stdexcept>
#include <string>
#include <vector>

using Tags = std::vector<std::pair<TopoDS_Shape, unsigned>>;
struct Catalog;
struct StepSession;
struct Shape {
  TopoDS_Shape body;
  Tags tags;
  std::set<unsigned> deleted;
  std::string warning;
  std::shared_ptr<const Catalog> catalog;
  std::shared_ptr<StepSession> step;
  std::shared_ptr<const std::vector<TopoDS_Shape>> strictMembers;
};
using Data = std::vector<double>;
Data meshSample(const TopoDS_Shape &, const Data &, std::atomic<size_t> *remaining = nullptr,
                bool indexed = false, unsigned recovery = 0);
TopoDS_Edge splineEdge(const Data &, size_t &, const gp_Pnt &, const Policy &);
TopoDS_Face splineProfile(const Data &, const Policy &);
TopoDS_Shape functionSurface(const Data &, const Policy &);
Data exactBounds(const TopoDS_Shape &, const Policy &);
Data productTree(const char *);
Data readNode(Shape &, const char *, const Data &);
Data strictCatalog(Shape &, const Shape &);
Data stepPartition(Shape &, const char *, int, int, const Data * = nullptr);
Data stepJoin(Shape &, const Shape *const *, size_t, const Data &);
Data readReference(Shape &, const char *, bool step, bool profile, bool entities);
Data referenceMember(const Shape &, double, Shape &, bool local = false, bool definition = true);

// The numeric values are part of forge_v2. Diagnostics never control dispatch.
enum class Status : unsigned {
  Ok = 0,
  Kernel = 1,
  Measurement = 2,
  Topology = 3,
  Boolean = 4,
  Feature = 5,
  Budget = 6
};
class BridgeError final : public std::runtime_error {
  static const char *prefix(Status code) {
    switch (code) {
    case Status::Measurement:
      return "measurement: ";
    case Status::Topology:
      return "topology: ";
    case Status::Boolean:
      return "boolean: ";
    case Status::Budget:
      return "budget: ";
    case Status::Feature:
      return "feature: ";
    default:
      return "";
    }
  }

public:
  const Status status;
  BridgeError(Status code, const std::string &message)
      : std::runtime_error(prefix(code) + message), status(code) {}
};
inline void check(bool ok, Status code, const char *message) {
  if (!ok)
    throw BridgeError(code, message);
}
inline void check(bool ok, const char *message) {
  check(ok, Status::Kernel, message);
}

inline NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>
indexOf(const TopoDS_Shape &s, TopAbs_ShapeEnum kind) {
  NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> map;
  TopExp::MapShapes(s, kind, map);
  return map;
}

// A mirrored plane can have a left-handed parametric basis. Face orientation
// alone does not determine which way the solid's normal points.
inline gp_Dir outwardNormal(const TopoDS_Face &face, const gp_Pln &plane) {
  auto normal = plane.Axis().Direction();
  if ((!plane.Direct()) != (face.Orientation() == TopAbs_REVERSED))
    normal.Reverse();
  return normal;
}

class BRepAlgoAPI_Algo;
class BRepBuilderAPI_MakeShape;
Shape history(BRepBuilderAPI_MakeShape &, const Shape &, unsigned,
              const Shape *tool = nullptr);
TopoDS_Shape clearancePrisms(const TopoDS_Shape &, const std::vector<TopoDS_Face> &,
                              const Data &, const Policy &);
Shape shellSolid(const Shape &, const Data &, unsigned, const Policy &);
struct TrackBoundary {
  TopoDS_Compound walls;
  TopoDS_Shape first, last;
};
using TrackBuilder = std::function<TopoDS_Shape(size_t, TrackBoundary *)>;
TopoDS_Shape cutTracks(size_t, const TrackBuilder &, const Policy &,
                       const std::string &);
TopoDS_Shape loftRegions(const std::vector<TopoDS_Face> &, bool ruled,
                         double loops, const Policy &);
void requireBoolean(const BRepAlgoAPI_Algo &, Shape *result = nullptr);
void validateTopology(const TopoDS_Shape &, int unique);
bool checkComplexity(const TopoDS_Shape &, bool &spline, int &faces);
Data summary(const TopoDS_Shape &, bool deep, const Policy &, bool detailed, bool profile = false,
             Data *timings = nullptr, int threads = 1);
Data checkRow(const TopoDS_Shape &, const Policy &, bool deep, bool profile, int threads);
Data edges(const Shape &, const Policy &);
Data faceInfo(const TopoDS_Shape &, const Policy &);
Data equivalent(const TopoDS_Shape &, const Data &, const Policy &);
Data thickness(const TopoDS_Shape &, const Data &, const Policy &);
Data topology(const TopoDS_Shape &, const Policy &);
Data ellipseInfo(const TopoDS_Shape &, const Policy &);
TopoDS_Face sectionFace(const TopoDS_Shape &);
Data nesting(const std::vector<TopoDS_Face> &, const Policy &);
TopoDS_Face perforate(const std::vector<TopoDS_Face> &, const Policy &);
TopoDS_Shape loftSolid(const std::vector<TopoDS_Face> &, bool ruled,
                       const Policy &);
TopoDS_Shape guidedSweep(const std::vector<TopoDS_Face> &, const Data &,
                         const Policy &);
TopoDS_Shape sweepSolid(const TopoDS_Face &, const Data &, const Policy &);
Data pathInfo(const Data &, const Policy &);
Data overlayQuery(Operation op, const TopoDS_Shape &, const TopoDS_Shape &,
                  const Data &, const Policy &, bool detailed);
void dispatch(Reply *, Operation, const Shape *const *, size_t, const double *,
              size_t, const char *, unsigned, const Policy &, bool);
