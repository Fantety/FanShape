---
name: fanshape
description: Create, inspect and edit parametric mechanical CAD in FanShape ForgeScript (.iforge). Use for sketches, sweeps, lofts, machining, datums, assemblies, motion, interference, read-only STEP/STP/BREP inspection, mating design and verified CAD, mesh or preview delivery.
---

# FanShape

Start with the driving constraint. Separate requirements from estimates; parameterize uncertain inputs. Check dimensions on simple builds. For edits and coupled designs recheck dependent interfaces, access and poses. Report assumptions and unverified requirements. No extra deliverables by default. Use supported ForgeScript, not Python or FCStd edits.

## Look up only what you need

CLI `fanshape spec --topic NAME` or MCP `inspect {"topic":"NAME"}` works without a model. `core` lists all topics. On `E_TYPE` use `error.suggestion` and `error.argument` if present. Examples show syntax, not intent.

| Topic | Use for | Examples |
|---|---|---|
| `core` | Centered solids, Boolean add/cut/intersect, index | [Bracket](examples/bracket.iforge) |
| `assets` | Locked files, rigid groups, upgrades, BOM, bundles, layout | [External assets](docs/Agent.md#持久化外部模型), [rigid groups](examples/paired-units.iforge) |
| `design` | Requirements, design order, edit checks | [Design guide](docs/Design.md), [travel window](examples/travel-window.iforge) |
| `parameters` | Expressions, rebuilds, profile timings, checkpoints | [Plate](examples/plate.iforge) |
| `profiles` | Datums, extrusion, revolve, loft, sweep | [Bound interfaces](examples/bound_interfaces.iforge), [rotor](examples/guided-rotor.iforge), [elbow](examples/tapered-elbow.iforge), [loft](examples/twin-reducer.iforge) |
| `sketches` | Constraints, curves, projections, groups, regions, diagnosis | [Projection](examples/elliptic-aperture.iforge), [sector](examples/sketch-sector.iforge) |
| `features` | Holes, slots, pockets, shell, fillet, chamfer | [Insert](examples/machined-insert.iforge), [tray](examples/shell-tray.iforge) |
| `patterns` | Arrays, transforms, mirror, align | [Flange](examples/flange.iforge) |
| `selectors` | Faces and edges by geometry or history | [Cover](examples/projected-cover.iforge) |
| `scene` | Interfaces, datums, dependencies, projections, anchors | [Mounted pin](examples/relative_datums.iforge) |
| `assembly` | Instances, mates, pose, DOF, redundancy | [Fixture](examples/fixture.iforge) |
| `motion` | Joints, limits, synchronized drives, sampled interference | [Lever](examples/indexing-lever.iforge), [stage](examples/linear-stage.iforge) |
| `paths` | Prescribed travel (`reach`), bends and sweep clearance (`path`) | [Clearance route](examples/clearance-route.iforge) |
| `inspection` | Features, faces, edges, adjacency, sections, measurements | [Mating plate](examples/mating-plate.iforge) |
| `reference` | Mixed CAD members, alignment, cross-model comparison | [Cross-model checks](docs/Agent.md#跨模型空间检查) |
| `structure` | Hole systems, coaxiality, symmetry, repetition, wall thickness | [Mixed mount](examples/mixed-mount.iforge), [shaft](examples/shaft.iforge) |
| `validation` | Topology, self-intersection, error, interference, warnings | [Agent reference](docs/Agent.md) |
| `views` | Keyframes, clipping, isolation, markers, .fscene | [View controls](docs/Agent.md#工程视图与场景交接) |
| `export` | Source, STEP/BREP, STL, PNG, file verification | [ForgeScript](docs/ForgeScript.md), [export checks](docs/Agent.md#导出与交付验证) |

## Build and edit

Use mm, degrees, right-handed Z-up. Centered primitives; `z0` sets bottom. One closed positive-volume solid per part. `param` is editable, `let` derived. `grid` takes total spans, not pitch.

```text
param width = 80
let span = width - 20
part plate = box(width,50,8)
  | hole(d=6,depth=through,at=grid(2,2,span,30),tag=mounts)
  | chamfer(top_outer,1)
```

Preserve source, names and comments. Numeric `set` replaces the whole parameter expression. Otherwise send complete revised source. Prefer semantic selectors (`edges(from=mounts)`) to IDs. Use `cut` for openings crossing boundaries.

Diagnose without committing: `inspect {"query":{"kind":"sketch","name":"s","file":"draft.iforge"}}`. Omit nested `file` for active sketches. Check `ready`, DOF, movable points, equations, regions and `profile_error` even on success.

## Work in the right space

- Any `instance` makes all parts definitions. Use instance names for world checks. Sketches, sections and mate `fa/fb` need local frames. `place.frame` takes a world pose or local-to-world mapping. Distinguish `space=part,owner=pin`, `space=instance,owner=mounted` and `space=world`. Never assume `consumer_defined` means world. Investigate `datum_warnings`; relabeling does not transform coordinates.
- Perpendicular `u,v` set axes. `datum_relative` uses base axes. `datum_align(local,target)` aligns all axes without flipping; it sets an initial pose, not a joint.
- After `eval`, pass these as `inspect.query` without `part` for the mounted pin:
  - `{"kind":"datums","name":"pin_tip","instance":"mounted"}` → `world_frame`, not `frame`.
  - `{"kind":"dependencies","name":"pin_tip","direction":"both"}` → direct edges and consumers.
  - `{"kind":"sketch","name":"pin_base","instance":"mounted"}` → `solved_world`, not `world` or topology. Require `projection.status=solved_pose_times_local` for local projections; never mix instance and draft.
- For the housing, `{"kind":"interfaces","definition":"housing","mode":"compact","type":"cylinder","axis":"z"}`. Page via `next_offset`. Filtering does not narrow `resolution.count`. Check intent before copying `forge_script`; prefer `datum_axis(housing,faces(axis=z,radius=bore_d/2),u=x)`. Recheck `datums` binding after edits. Refine ambiguous rules, never pick the first ID or bind world faces.
- Check `assembly` poses, DOF, drift and joint coordinates, then static `interference`. Specify `pairs` for `motion` or pairs go unchecked. Review `first_issue` and `failed_ranges`. Samples neither commit nor prove continuous clearance. Rebuild the chosen pose before export.

## External CAD and delivery

- Temporary read: `inspect {"file":"input.step"}`. Select 1-based `member`, pin `asset.sha256` as `sha256`, follow `next_offset`. IDs are digest/member or revision/part local. Query `features` for geometry, `relations` with `detail:true`, `adjacency` and local `thickness`. Check `partial`, `limitations`, `solid_check`. Do not infer history, fit or global minima.
- Persistent reuse: copy verified `forge_script` from `reference`, not a strict solid number. Place read-only definitions explicitly. Inspect `interfaces` and `definition` before world checks. Use `assets` and `asset_diff` before confirming digest/member via `eval.asset_updates`. Reopen `export.bundle` at `main.iforge`. Layout previews never commit or validate; rebuild exact before verification or exchange.
- Inspect written STEP/BREP/STL via `query.kind=export`; compare exact files to the active design. Require `verified`, not just export success.

## Run

Resolve `manifest.json` beside **this SKILL.md** and use its relative `cli` with bundled runtime. If missing, request the complete package. Work in a writable user project with existing directories and fresh output names. Never overwrite loaded source.

Below, `fanshape` means the resolved executable, not a global command. In PowerShell run `& $cli` with its full path.

CLI starts fresh each call. Reopen saved source. Check exit status and `--json`; troubleshoot with `doctor --json`.

```sh
fanshape eval plate.iforge --set width=160 --save v2.iforge --out v2.step --json
fanshape lint v2.iforge --json
```

For MCP keep one `fanshape mcp` stdio connection. Use absolute file paths. Example `tools/call` arguments:

```jsonl
{"name":"eval","arguments":{"code":"param t=6; part p=box(80,50,t) | hole(d=8)"}}
{"name":"tx","arguments":{"action":"checkpoint","tag":"base"}}
{"name":"eval","arguments":{"set":{"t":8}}}
{"name":"inspect","arguments":{"lint":true}}
{"name":"export","arguments":{"paths":["v2.iforge","v2.step","v2.png"],"view":"iso"}}
```

- `eval`: full `code` or `.iforge` `file`, optional `set` and `out`. `set` alone returns a delta, not deletions. `inspect {}` gives the full summary. Omit unused fields, not `null`.
- Check `isError`, `valid`, dimensions, volume and `validation` warnings. Measure from `structuredContent` or CLI JSON, never rounded text or previews. Failed builds preserve the last commit. `tx` checkpoint/rollback need `tag`; undo/reset omit it. Reset does not remove files.
- `.iforge` saves all source; geometry and previews honor `part` or `selection`, not both. Refresh `stale` outputs. On `E_EXPORT` check `revision`, `state_changed`, `exports`, `failures`: the design may have committed. Retry only failed targets via `export`; on CLI reopen the saved revision or reproduce inputs and overrides.

[ForgeScript](docs/ForgeScript.md) · [Grammar](grammar/ForgeScript.ebnf) · [Agent protocol](docs/Agent.md) · [Examples](examples/)
