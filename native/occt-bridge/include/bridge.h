#pragma once
#include <cstddef>
struct Shape;
struct Reply {
  Shape *shape;
  double *data;
  size_t count;
  char error[1024];
};
// All borrowed arguments are valid only during the call. Release returned
// shape/data with drop_shape/drop_data on this same ABI.
extern "C" __declspec(dllexport) void forge_v1(Reply *result, const char *op,
                                               const Shape *const *shapes,
                                               size_t n, const double *values,
                                               size_t count, const char *path,
                                               unsigned feature) noexcept;
