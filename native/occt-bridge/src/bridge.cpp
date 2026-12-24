#include "internal.hxx"
#include <Standard_Failure.hxx>
#include <Standard_Version.hxx>
#include <cstdio>
#include <cstring>
#include <iterator>
static_assert(OCC_VERSION_MAJOR == 8 && OCC_VERSION_MINOR == 0 &&
                  OCC_VERSION_MAINTENANCE == 2,
              "OCCT 8.0.2 required");
static constexpr Policy defaults{1.e-6,  1.e-6,  1.e-6, 1.e-10,
                                 1.e-10, 1.e-10, 1.e-7};

static Status invoke(Reply *res, Operation op, const Shape *const *input,
                     size_t n, const double *values, size_t count,
                     const char *path, unsigned tag, const Policy &policy,
                     bool detailed) noexcept {
  try {
    dispatch(res, op, input, n, values, count, path, tag, policy, detailed);
    return Status::Ok;
  } catch (const BridgeError &ex) {
    snprintf(res->error, sizeof res->error, "%s", ex.what());
    return ex.status;
  } catch (const Standard_Failure &ex) {
    snprintf(res->error, sizeof res->error, "OCCT: %s", ex.GetMessageString());
  } catch (const std::exception &ex) {
    snprintf(res->error, sizeof res->error, "%s", ex.what());
  } catch (...) {
    std::snprintf(res->error, sizeof res->error, "%s", "unknown OCCT error");
  }
  return Status::Kernel;
}

extern "C" void forge_v1(Reply *res, const char *name,
                         const Shape *const *input, size_t n,
                         const double *values, size_t count, const char *path,
                         unsigned tag) noexcept {
  if (!res)
    return;
  if (name) {
#define FORGE_OP(key, id)                                                      \
  if (!strcmp(name, #key)) {                                                   \
    invoke(res, Operation::key, input, n, values, count, path, tag, defaults,  \
           false);                                                             \
    return;                                                                    \
  }
#include "operations.inc"
#undef FORGE_OP
  }
  std::snprintf(res->error, sizeof res->error, "%s", "unknown bridge operation");
}
extern "C" void forge_v2(ReplyV2 *out, const RequestV2 *req) noexcept {
  static constexpr Operation ops[] = {
#define FORGE_OP(name, id) Operation::name,
#include "operations.inc"
#undef FORGE_OP
  };
  if (!out)
    return;
  *out = {};
  if (!req || req->version != 2 || req->size != sizeof(RequestV2) ||
      unsigned(req->op) >= std::size(ops)) {
    out->status = static_cast<unsigned>(Status::Kernel);
    std::snprintf(out->payload.error, sizeof out->payload.error, "%s", "invalid ABI request");
    return;
  }
  auto &r = out->payload;
  if ((req->count && !req->values) || (req->n && !req->input) ||
      (req->op == Operation::drop_shape && req->n != 1) ||
      ((req->op == Operation::step_scene || req->op == Operation::step_tree ||
        req->op == Operation::read_reference ||
        (req->op >= Operation::step && req->op <= Operation::read_brep)) &&
       !req->path)) {
    out->status = static_cast<unsigned>(Status::Kernel);
    std::snprintf(r.error, sizeof r.error, "%s", "invalid ABI buffers");
    return;
  }
  out->status = static_cast<unsigned>(invoke(&r, req->op, req->input, req->n,
                                             req->values, req->count, req->path,
                                             req->tag, req->tolerance, true));
  out->kind = r.shape ? 1 : r.data ? 2 : 0;
  if (r.shape)
    snprintf(out->warning, sizeof out->warning, "%s", r.shape->warning.c_str());
}
