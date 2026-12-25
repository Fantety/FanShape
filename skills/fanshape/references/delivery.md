# Inspection and delivery

## Read external parts

`fanshape inspect FILE.step --json` lists solids. Choose a 1-based `--member` for strict inspection and pin the reported `asset.sha256` with `--sha256` when paging. `--query` takes a JSON object, for example `{"kind":"features","detail":true}`. Follow `next_offset`; IDs are local to the particular model or digest/member. Use `relations`, `adjacency`, `section` and local `thickness` to resolve specific questions. A section length is not an area. Check `partial`, `limitations` and `solid_check`; measured geometry does not establish fit, history or global minimum thickness.

For mixed topology use `{"kind":"reference","offset":0,"limit":8}`. Choose a verified occurrence by `query.member` (the `member` field **inside** this object), not `--member`. Use its `forge_script` for persistent reuse. Inspect definition-space interfaces before placement. Compare `assets` and `asset_diff` before explicitly approving any change of pinned file, member or digest. Layout previews are not exact validation.

## Check written files

Use fresh output paths in existing directories. `export SOURCE --out part.step --out part.brep --json` rebuilds from the saved file. `--part` or repeated `--selection` filters geometry, never the editable source. Match the same selection on readback. Use `export SOURCE --bundle NEW_DIR --json` for locked dependencies and reopen `NEW_DIR/main.iforge` after moving the directory.

- STEP/BREP: `inspect part.step --against SOURCE --json` checks solid counts, size, position and volume. Require `verified` and `checks.source_match`; this is not a proof of shape identity.
- Binary STL: `inspect part.stl --query '{"kind":"export"}' --json`. Check status, triangles, normals and boundary edges. `warning`, `failed` and `unchecked` are not verified results.
- PNG is a preview. Keep center, span, direction and size fixed across comparisons. A `.fscene` already has world-space triangles: do not reapply transforms or use the triangles as exact geometry.

## Optional PowerShell batch tools

Only when a full review set is requested, run [Publish-Design.ps1](../scripts/Publish-Design.ps1) with `-Source` paths, a **new** `-Destination`, the resolved absolute `-Cli` path and optional `-EnvelopeMm 110,100,100`. Read each `checks.json`, including STEP, STL and world-axis envelope status. This is not a fit or manufacturing certificate.

[Convert-SceneToObj.ps1](../scripts/Convert-SceneToObj.ps1) takes `-Scene` and a **new** `-Destination`. It writes OBJ/MTL groups, triangles and colors without constraints. Interpret them in mm, Z-up.
