# Inspection and delivery

## Read external parts

`fanshape inspect FILE.step --json` lists solids. Choose a 1-based `--member` for strict inspection and pin the reported `asset.sha256` with `--sha256` when paging. `--query` takes a JSON object, for example `{"kind":"features","detail":true}`. Follow `next_offset`; IDs are local to the particular model or digest/member. Use `relations`, `adjacency`, `section` and local `thickness` to resolve specific questions. A section length is not an area. Check `partial`, `limitations` and `solid_check`; measured geometry does not establish fit, history or global minimum thickness.

For mixed topology use `{"kind":"reference","offset":0,"limit":8}`. Choose a verified occurrence by `query.member` (the `member` field **inside** this object), not `--member`. Use its `forge_script` for persistent reuse. Inspect definition-space interfaces before placement. Compare `assets` and `asset_diff` before explicitly approving any change of pinned file, member or digest. Layout previews are not exact validation.

## Large CAD workflow

Use a private writable project directory, outside the Skill and outputs. The optional `--cad-cache` stores derived CAD data, including geometry, not just filenames. Reuse it for this project's inspect, preview and pinned external assets in eval/export. Do not exchange caches with untrusted parties, include them in deliverables, or confuse them with `--cache` for layout. Deleting this directory when not in use only loses acceleration. File bytes are rehashed on each request. For native projects, PNG and FScene reuse meshes keyed by the validated local B-Rep, not the part name or placement. Rebuilding the design and its pinned dependencies is still required. Pin `--sha256` from the first response to reject an intervening edit.

```sh
fanshape eval --code 'part pin=cyl(3,12)' --out sample.step --no-overwrite --json
fanshape inspect sample.step --query '{"kind":"tree"}' --cad-cache cad-cache --profile --json
fanshape preview sample.step --cad-cache cad-cache --view iso --out sample.png --no-overwrite --profile --json
fanshape preview sample.step --cad-cache cad-cache --show-partial --out diagnostics.png --no-overwrite --json
fanshape inspect sample.step --cad-cache cad-cache --member-timeout-ms 30000 --query '{"kind":"reference","limit":4}' --json
fanshape inspect sample.step --cad-cache cad-cache --query '{"kind":"batch","queries":[{"kind":"tree"},{"kind":"reference","member":1,"detail":{"kind":"features"}},{"kind":"reference","member":1,"detail":{"kind":"faces"}}]}' --json
```

- `tree` reads STEP product names and source paths only. For a chosen `nodes[].path`, pass the actual numbers to `{"kind":"node","path":[12,54],"reference":{"member":1,"verify":true}}` or `preview --node 12/54`. A node may contain many bodies; its unchecked default page and its local numbers do not identify global members. Never guess correspondence. Use full `reference` for persistent selectors. `batch` accepts up to 64 tree, node and reference queries; repeated queries on a path share one catalog. Omit the node’s `reference` object for an unchecked page, or set `verify` explicitly inside it. Check each result and each member's status separately.
- For STEP/STP/BREP use `--selection member_1` (repeatable), or `--preview '{"isolate":["member_1"],"markers":[[0,0,0]]}'`. The view options are the same as for design PNGs. `total` counts transferred members; `selected` is after selection/visibility. Check `complete`, `meshed`, `unverified`, `failures` (member/path/reason), and `quality` including `met_target` and `warnings`. A partial preview may exit successfully. Even a complete PNG is **not** validation; never use it to accept a part, a clearance or an export.
- The default target is 0.05 mm. Only for an explicitly requested rough look, `fanshape preview sample.step --quick --out rough.png --cad-cache cad-cache --json` uses a separate single-pass 0.5 mm display cache. Remove `--quick` for a fine render. Neither mode certifies the input.
- Large STEP display/reference can reuse an explicit cache of entity dependencies. A subset failure retries full readers, then serial. For profiles compare `step_parsed_entities`, `step_partition_imbalance` and `step_subset_fallbacks`; `--jobs 1` keeps serial reading.
- Fine external preview tries up to two additional passes only on missing or off-target definitions. Check `recovered`, `quality.unmet_members` and `mesh_diagnostics` (per-definition recovery candidates, not stable face IDs). Use `final_mesh.source` and `final_mesh.evidence` for the displayed result, not a rejected trial (`selected=false`). `rebuilt` lists accepted interior refinements. Face analysis distinguishes sampled UV error, spatial deviation, surface/node mismatch and degeneracy. Missing evidence is unknown, never zero. `edge_samples` counts added shared edge samples; `errors` can explain an unavailable candidate. Default hides incomplete parts. `--show-partial` marks surviving faces magenta, never with `--quick`. `selected = meshed + partial + undrawable`; partial occurrences remain in `failures`. No surface repair or certification.
- Optional `inspect --member-timeout-ms N` isolates each verified `reference` or `node` member including detail, also in a `batch`. `E_CHECK_TIMEOUT` means `indeterminate`, neither accepted nor rejected. Review all rows, retry without the limit for full evidence. Global timeout still applies. Engineering and delivery checks cannot opt out of full validation.
- Large STEP reference/display transfers can use independent reader processes with a separate cache namespace; ambiguous graphs fall back to serial. `--jobs 1` gives a serial comparison. The default is bounded by logical CPUs and the memory budget. `--profile --json` records wall time, actual computations, cache hits, and worker peak RSS where available. A raster hit reuses an identical camera, not a fresh redraw. Add `--redraw` to preview to bypass only the PNG cache; `mesh_restore_ms` is elapsed time, while `cache_read_ms` adds up work across threads. `worker_average_cores` is summed worker CPU time divided by worker elapsed time, not the requested thread count. See `fanshape spec --topic reference`.

## Check written files

STEP/STP/BREP are checked on staged bytes against this exact build and selection before publication. Read each `exchange_checks` entry: `published` and `verified` must both be true. A rejected file preserves the old destination; `E_EXPORT` (exit 5) does not discard other successful outputs. `--skip-verify` is diagnostic only, returns `skipped` and does not qualify for delivery. Reopen saved sources independently with `--against` when validating a portable project, changed file or stronger evidence. Save JSON objects in UTF-8 and use `--query '@checks.json'` or `--preview '@view.json'` to avoid shell escaping.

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

### Conservative material evidence

For a Boolean orientation failure near singular edges, `material.method:conservative_subset` retains `primary_error` and checks a smaller common solid on independent exact copies. Both original directional thresholds still apply, including all discarded material. `subset_attempts` and `subset_confirmed` count candidate edges, not unique members. An insufficient bound is unresolved, not a mismatch or permission to relax thresholds. This optional evidence neither repairs the file nor proves complete equivalence or functional fit.
