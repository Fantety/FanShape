---
name: fanshape
description: Create, inspect or revise parametric mechanical CAD in FanShape ForgeScript (.iforge). Use for constrained sketches, sweeps and lofts, machined parts, datum alignment, face and axis references, assembly poses, joint motion, interference checks, STEP/BREP or STL export and PNG previews. Inspect external STEP/STP/BREP read-only to measure parts, design mating geometry and verify written export files.
---

# FanShape

Use the bundled CLI for independent jobs or the four MCP tools for a live design. **Discover syntax first:** `fanshape spec` or `inspect {"topic":"core"}` needs no model. Load only relevant guides with `spec --topic NAME` or `inspect {"topic":"NAME"}`. On `E_TYPE` check `error.argument` for expected and actual types; examples show syntax, not intent.

## Decide what needs proof

Start with the constraint that drives the design, not a fixed modeling order. Separate requirements from estimates; keep uncertain inputs adjustable. Model relationships, including access or changing poses when relevant. For simple work, compare the requested dimensions with the build summary. For coupled requirements or edits, see `topic=design`: recheck affected interfaces and preserved constraints, not just `valid`. Report material assumptions and what remains unverified. No extra files or reports by default.

## What can I do?

| Topic | Choose it for | Example |
|---|---|---|
| `core` | Centered primitives, unions, cuts, intersections and the capability index | [Bracket](examples/bracket.iforge) |
| `assets` | Pin reusable CAD definitions, mate interfaces, inspect upgrades and BOM, package projects or preview cached layouts | [External assets](docs/Agent.md#持久化外部模型), [rigid groups](examples/paired-units.iforge) |
| `design` | Decide what to model first, verify requirements and preserve intent across changes | [Design guide](docs/Design.md), [travel window](examples/travel-window.iforge) |
| `parameters` | Editable dimensions, derived expressions, dependencies, incremental rebuilds, opt-in `profile` timings and checkpoints | [Plate](examples/plate.iforge) |
| `profiles` | Define and align datums, bind planes and axes; extrude, revolve, loft and sweep | [Bound interfaces](examples/bound_interfaces.iforge), [rotor](examples/guided-rotor.iforge), [elbow](examples/tapered-elbow.iforge), [loft](examples/twin-reducer.iforge) |
| `sketches` | Constraints, dimensions, arcs, ellipses, projected references, rigid groups, regions, draft diagnostics and solved points | [Projection](examples/elliptic-aperture.iforge), [sector](examples/sketch-sector.iforge) |
| `features` | Machine holes, counterbores, countersinks, slots and pockets; shell, fillet or chamfer | [Insert](examples/machined-insert.iforge), [tray](examples/shell-tray.iforge) |
| `patterns` | Linear, rectangular and radial arrays; move, rotate, mirror and align | [Flange](examples/flange.iforge) |
| `selectors` | Select edges and faces by geometry, direction, dimensions or edge history | [Cover](examples/projected-cover.iforge) |
| `scene` | Inspect datums, dependencies, definition interfaces, world projections and scene anchors | [Mounted pin](examples/relative_datums.iforge) |
| `assembly` | Reuse definitions, place instances, ground and mate, check poses, free motion and redundancy | [Fixture](examples/fixture.iforge) |
| `motion` | Revolute, prismatic, cylindrical, spherical and planar joints, limits, synchronized drives and sampled interference | [Lever](examples/indexing-lever.iforge), [stage](examples/linear-stage.iforge) |
| `paths` | Check prescribed movement without mates (`reach`), or bend radius, section frames and sweep clearance (`path`) | [Clearance route](examples/clearance-route.iforge) |
| `inspection` | Read active or external geometry; recognize features, inspect adjacency, faces, edges and sections; measure active pairs and check written exports | [Mating plate](examples/mating-plate.iforge) |
| `reference` | Page mixed STEP/BREP occurrences; align and compare digest-pinned solids with parts, instances or other files | [Cross-model checks](docs/Agent.md#跨模型空间检查) |
| `structure` | Find datums, coaxial segments, hole systems, symmetries, repetitions and local wall thickness | [Mixed mount](examples/mixed-mount.iforge), [shaft](examples/shaft.iforge) |
| `validation` | Check topology, self-intersection, measurement error, warnings, clearance and fixed-pose interference | [Agent reference](docs/Agent.md) |
| `views` | Review keyframes, isolation, clipping, markers and .fscene renderer handoff | [View controls](docs/Agent.md#工程视图与场景交接) |
| `export` | Save editable source, exact STEP/BREP, STL mesh or PNG views of a scene or named solid; independently verify written files | [ForgeScript](docs/ForgeScript.md), [export checks](docs/Agent.md#导出与交付验证) |

## Choose the workflow

- **New design:** use mm, degrees, right-handed Z-up. Primitives are centered unless positioned; `z0` sets the bottom. Each `part` must yield one closed, positive-volume solid. Use `param` for editable dimensions and `let` for derived values. Example:

```text
param width = 80
let span = width - 20
part plate = box(width,50,8)
  | hole(d=6,depth=through,at=grid(2,2,span,30),tag=mounts)
  | chamfer(top_outer,1)
```

- **Edit:** preserve the user's `.iforge`, names and comments. Numeric `set` replaces the entire selected `param` expression. For other edits send the complete revised design, not a patch. `grid` takes total spans, not pitches. Use `cut` for openings that cross a boundary. Prefer `vertical`, `top_outer` or `edges(from=mounts)` over revision-local IDs.
- **Diagnose a sketch:** `inspect` with `{"query":{"kind":"sketch","name":"s","file":"draft.iforge"}}` checks a named sketch without committing. Omit the nested file for an active sketch. Check `ready`, `dof`, `movable`, `equations`, `regions` and `profile_error` even on success.
- **Linked assets:** For persistent reuse inspect `query={"kind":"reference","member":1}` and copy a verified `forge_script`, not a strict solid number. Place the read-only definition explicitly. Use `interfaces`, paired `fa/fb`, and `definition` queries before world checks. For upgrades inspect `assets` and `asset_diff`; confirm the new digest and member in `eval.asset_updates`. Use `bom`, `selection` and `export.bundle` to deliver and reopen `main.iforge`. A cached `mode=layout` preview never commits or verifies geometry; rebuild exact before clearance checks or exchange.
- **External CAD:** `inspect {"file":"input.step"}` first. Select a 1-based `member`, pin `asset.sha256` as `sha256` on repeat reads. Use `query.kind=structure` for layout or `features` for geometry (`topic=features` teaches machining). Follow `next_offset`; IDs are local to digest/member or revision/part.
- **Delivery:** inspect written STL/STEP/BREP with `query.kind=export`; use `compare` for exact files against the active design. Check `verified`, not just tool success. See `topic=export`.
- **Mating design:** use `relations` with `detail:true`, `adjacency` and local `thickness`. Check `partial`, `limitations`, `solid_check`. External reads are read-only; use verified interfaces and explicit clearance in an independent design. Do not infer history, fit or global minima.
- **Assembly:** any `instance` makes all parts definitions. Use instance names. Check `assembly` poses, DOF, drift, redundancy and joint coordinates, then `interference` for static pairs. For `motion` specify `pairs` (otherwise unchecked); inspect `first_issue` and `failed_ranges`. Samples never commit or prove continuous clearance. Rebuild a desired pose before export.

## Choose the coordinate space before reuse

- `place.frame` takes a world pose or a definition-to-world mapping. Use `space=world` for targets, `space=part,owner=pin` for a shared local interface, or `space=instance,owner=mounted` for one occurrence. Sketches and sections need definition-local frames; joint `fa/fb` need each endpoint's local frame. `consumer_defined` is not evidence of world space.
- Use perpendicular axes or triples for `u,v` (e.g. `u=y,v=z`), coordinates for positions. `datum_relative` uses the base's axes. `datum_align(local,target)` aligns all axes without flipping normals. It sets an initial pose, not a moving link; use mates or joints for motion.
- Check `datum_warnings` even when `valid=true`. They do not change coordinates. Trace the reported consumer and owner before editing; do not relabel a frame just to clear a warning.

For the [mounted pin](examples/relative_datums.iforge), pass one object below to CLI `inspect SOURCE --query` with `--json`, or as the `query` field of MCP `inspect` after `eval`. Omit outer `part`.

| Need | Query | Read |
|---|---|---|
| Solved interface | `{"kind":"datums","name":"pin_tip","instance":"mounted"}` | `entries.pin_tip.world_frame`, not local `frame` |
| Inputs, owner and consumers | `{"kind":"dependencies","name":"pin_tip","direction":"both"}` | Direct `edges` and argument paths, not a transitive closure |
| Solved sketch point | `{"kind":"sketch","name":"pin_base","instance":"mounted"}` | `points.center.solved_world`, not `definition` or its legacy alias `world` |

Require `projection.status=solved_pose_times_local` for local projections. Choose the actual instance; never combine it with draft input. Solved sketch points are not downstream topology. Use `assembly` for `instances[name].definition`, `scene` for world geometry.

### Bind a plane or cylinder in the active design

For [this housing](examples/bound_interfaces.iforge), query `{"kind":"interfaces","definition":"housing","mode":"compact","type":"cylinder","axis":"z"}`. Filter by plane `normal` or cylinder `axis` and `radius`. Follow `next_offset`; filtering does not narrow `resolution.count`.

Check intent before reusing `entries[].forge_script`. Prefer `datum_axis(housing,faces(axis=z,radius=bore_d/2),u=x)` over fixed measurements. Do not bind world selectors, external faces or IDs. Recheck `binding` via `datums` after edits; refine ambiguous rules instead of picking the first match. See [binding limits](docs/Agent.md).

## Run the bundled CLI

Resolve the directory of **this SKILL.md**, not the working directory. Use the relative `cli` in its `manifest.json` (skill: `bin/fanshape` or `bin/fanshape.exe`; portable: executable at root). Keep the runtime alongside it. If missing, request the complete package rather than a global CLI, SDK or separate binary. Work in a writable user project, not inside the skill. Use existing output directories and fresh names unless replacement was requested. The loaded source cannot be overwritten.

Linux / macOS (skill layout):

```sh
skill='/absolute/path/to/fanshape'
cli="$skill/bin/fanshape"
"$cli" spec
"$cli" eval "$skill/examples/plate.iforge" --set width=160 --save plate-v2.iforge --out plate-v2.step --out plate-v2.png --json
"$cli" inspect plate-v2.iforge --query '{"kind":"structure"}' --json
```

Windows PowerShell:

```powershell
$skill = Split-Path -LiteralPath 'C:\absolute\path\to\fanshape\SKILL.md'
$cli = Join-Path $skill (Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $skill 'manifest.json') | ConvertFrom-Json).cli
& $cli spec
& $cli eval (Join-Path $skill 'examples\plate.iforge') --set width=160 --save plate-v2.iforge --out plate-v2.step --out plate-v2.png --json
& $cli lint plate-v2.iforge --json
```

Each call starts fresh. Reopen the saved source on later calls. Check exit status and `--json`; use `doctor --json` for runtime issues. These are examples, not required startup steps.

## Use a persistent MCP session

Start the bundled executable with `mcp` over stdio. Keep the same connection; use absolute paths for real files. Example `tools/call` parameters:

```jsonl
{"name":"eval","arguments":{"code":"param t=6; part p=box(80,50,t) | hole(d=8)"}}
{"name":"tx","arguments":{"action":"checkpoint","tag":"base"}}
{"name":"eval","arguments":{"set":{"t":8}}}
{"name":"inspect","arguments":{"lint":true}}
{"name":"export","arguments":{"paths":["v2.iforge","v2.step","v2.png"],"view":"iso"}}
```

- `eval` accepts full `code` **or** `.iforge` `file`, optionally `set` and `out`. Only `set` without source returns a delta: omitted parts are not deleted. Call `inspect` with `{}` for the full summary. Omit unused query fields, not `null`. Use `part` to focus on one active part or instance.
- Check `isError`, `valid` when present, dimensions, volume and `validation` warnings. Use full-precision `structuredContent` or CLI `--json`, not rounded text or previews. Failed builds preserve the last commit. `tx` checkpoint/rollback require `tag`; undo/reset omit it. Reset clears the session, not disk files.
- `.iforge` always saves the whole source. Geometry and previews honor `part` or `selection`, not both. Re-export `stale` paths as needed. On `E_EXPORT` check `revision`, `state_changed`, `exports` and `failures`: the model may have committed. Retry only failed targets with `export` in the same session; on CLI reopen the saved revision or reproduce its inputs and overrides.

For detailed constraints and request examples see [ForgeScript](docs/ForgeScript.md), [grammar](grammar/ForgeScript.ebnf), [Agent protocol](docs/Agent.md) and [examples](examples/). Use supported ForgeScript operations, not arbitrary Python or FCStd editing.
