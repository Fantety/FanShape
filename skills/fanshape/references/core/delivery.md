# Inspection and delivery

## Read external parts

`fanshape inspect FILE.step --json` lists solids. Choose a 1-based `--member` for strict inspection and pin the reported `asset.sha256` with `--sha256` when paging. `--query` takes a JSON object, for example `{"kind":"features","detail":true}`. Follow `next_offset`; IDs are local to the particular model or digest/member. Use `relations`, `adjacency`, `section` and local `thickness` to resolve specific questions. A section length is not an area. Check `partial`, `limitations` and `solid_check`; measured geometry does not establish fit, history or global minimum thickness.

For mixed topology use `{"kind":"reference","offset":0,"limit":8}`. Choose a verified occurrence by `query.member` (the `member` field **inside** this object), not `--member`. Use its `forge_script` for persistent reuse. Inspect definition-space interfaces before placement. Compare `assets` and `asset_diff` before explicitly approving any change of pinned file, member or digest. Layout previews are not exact validation.

## Check written files

Use fresh output paths in existing directories. `export SOURCE --out part.step --out part.brep --no-overwrite --json` rebuilds from the saved file. Use `--no-overwrite` on `eval` too: it protects each `--out` and `--save` independently; otherwise files may be replaced. Use distinct paths outside cache and bundle directories. Check `exports` and `failures` before retrying only failed targets from the newly saved source. `--part` or repeated `--selection` filters geometry, never the editable source. Match the same selection on readback. Use `export SOURCE --bundle NEW_DIR --json` for locked dependencies and reopen `NEW_DIR/main.iforge` after moving the directory.

- STEP/BREP: `inspect part.step --against SOURCE --json` checks solid counts, size, position and volume. Require `verified`, `verification_scope=summary` and `checks.summary_match` (legacy `source_match`). Read `unchecked`. Matching summaries can hide relocated holes, slots or cavities. Use the additional checks below as needed and pin `asset.sha256` with `--sha256` on follow-ups. A new invocation does not know which edit produced the bytes.
- Binary STL: `inspect part.stl --query '{"kind":"export"}' --json`. Check status, triangles, normals and `mesh_class`. For `multiple_components` inspect separate solids; for `edge_defects` review boundary, nonmanifold and orientation counts. A `single_closed_component` is not manufacturing certification. `warning`, `failed` and `unchecked` are not verified results.
- PNG is a preview. Keep center, span, direction and size fixed across comparisons. A `.fscene` already has world-space triangles and optional unit `normals[i][j]` at `triangles[i][j]`: do not reapply transforms, weld normals across creases or use the triangles as exact geometry. Use flat shading if absent. STL always stores facet normals.

### Curved surfaces

Run from the Skill root with fresh paths, using the resolved CLI and the [spring example](../../assets/examples/function-spring.iforge):

```powershell
fanshape export assets/examples/function-spring.iforge --out spring.png --out spring.stl --out spring.fscene --view iso --size 768 --no-overwrite --json
```

Check `mesh_quality[]` by output `path`. Formal meshes target 0.05 mm per object in up to three passes, without changing exact CAD. Read `estimated_mm` (sampled maximum, not a certified bound; `null` if unknown), `met_target`, `triangles`, `attempts` (maximum across objects), `fallback_corners` and `warnings`. Refinement stops at the scene budget; a usable mesh may be delivered with warnings. Check STL topology separately. Layout uses cached 0.5 mm previews (`attempts=0`); older caches use flat shading. Review `cache.warnings` at preparation. A real tangent break in the design will remain even with smooth shading; check path tangency separately from sweep section easing.

## Compare material and critical interfaces

For example, compare a prior STEP with a saved design containing part `p` and a right-hand cylindrical face centered at x=24 mm:

```powershell
fanshape inspect old.step --against changed.iforge --query '{"kind":"export","material":true,"interfaces":[{"id":"right","part":"p","face":{"type":"cylinder","radius":3,"x":24},"tolerance":0.01}]}' --json
```

- Keep either option or both. `--against` sets the comparison; match the exported selection. `material` checks both directional volume differences from the common solid (mm³), not fit. Read `source_only` and `readback_only`, ranges and thresholds. A tiny difference can hide an important feature. An empty intersection without independent separation remains unresolved.
- For `interfaces`, use 1–64 distinct IDs. Find a unique world-space source face with `inspect SOURCE --part NAME --query '{"kind":"faces"}' --json`. Use `type` plane or cylinder, `normal` or `axis`, `radius`, `area`, `wires` and/or face centroid `x/y/z` as appropriate, never face numbers. `tolerance` (mm, at least 0.000001) bounds centroid distance and, for cylinders, radius and axis-end differences. Direction, area, wire count and cylinder side also matter. This does not compare complete trimmed boundaries.
- Require `verified`, `verification_scope=enhanced` and `checks.evidence_match=true`. Inspect `evidence.candidates` for failures and `evidence.pairs` for unique assignments, not `comparison.pairs`. When `unchecked`, refine ambiguous selectors or export and check a smaller selection. A summary pass alone is insufficient. See `spec --topic export` for limits.

For large STEP/BREP files, add `--query '{"kind":"export","offset":0,"limit":32}'` to the `--against` call. This pages member and pair details only; verification still covers the complete selection.

## Optional PowerShell batch tools

Only when a full review set is requested, run [Publish-Design.ps1](../../scripts/Publish-Design.ps1) with `-Source` paths, a **new** `-Destination`, the resolved absolute `-Cli` path and optional `-EnvelopeMm 110,100,100`. Read each `checks.json`, including STEP, STL and world-axis envelope status. This is not a fit or manufacturing certificate.

[Convert-SceneToObj.ps1](../../scripts/Convert-SceneToObj.ps1) takes `-Scene`, a **new** `-Destination` and optional `-Cli`. It calls `fanshape obj scene.fscene NEW_DIR --json`, which streams one world-space object at a time. It writes OBJ/MTL groups, triangles, optional corner normals (`vn`) and colors without constraints. Interpret them in mm, Z-up.
