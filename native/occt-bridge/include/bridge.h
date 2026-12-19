#pragma once
#include <cstddef>
#ifdef _WIN32
#define FORGE_EXPORT __declspec(dllexport)
#else
#define FORGE_EXPORT __attribute__((visibility("default")))
#endif
struct Shape;
struct Reply {
  Shape *shape;
  double *data;
  size_t count;
  char error[1024];
};
// All borrowed arguments are valid only during the call. Release returned
// shape/data with drop_shape/drop_data on this same ABI.
extern "C" FORGE_EXPORT void forge_v1(Reply *result, const char *op,
                                               const Shape *const *shapes,
                                               size_t n, const double *values,
                                               size_t count, const char *path,
                                               unsigned feature) noexcept;

// V2 uses a sized request, a fixed operation id and explicit response kind.
// Legacy callers can continue to use forge_v1 and its original data layout.
struct Policy {
  double length, direction, relative, area, volume, integration, fuzzy;
};
enum class Operation : unsigned {
#define FORGE_OP(name, id) name = id,
#include "operations.inc"
#undef FORGE_OP
};
struct RequestV2 {
  unsigned version, size;
  Operation op;
  unsigned tag;
  const Shape *const *input;
  size_t n;
  const double *values;
  size_t count;
  const char *path;
  Policy tolerance;
};
struct ReplyV2 {
  Reply payload;
  unsigned kind, status;
  char warning[1024];
};
extern "C" FORGE_EXPORT void forge_v2(ReplyV2 *,
                                               const RequestV2 *) noexcept;
