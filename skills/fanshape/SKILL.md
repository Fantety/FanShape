---
name: fanshape
description: Create or revise precise parametric mechanical CAD with FanShape ForgeScript (.iforge). Use for constrained sketches, sweeps and lofts, machined parts, assemblies, joint motion sampling, interference checks, geometric validation, STEP/BREP or STL export and PNG previews. Inspect external STEP/STP/BREP read-only to recognize features, measure walls and design mating parts. Not for editing imported solids, dynamics or continuous collision certification.
---

# FanShape

Use the bundled CLI for independent jobs or the four MCP tools for a live design. No GUI is needed. **Discover before guessing syntax:** run `fanshape spec` or call `inspect` with `{"topic":"core"}` alone, even before loading a model. For details use `spec --topic NAME` or `inspect` with `{"topic":"NAME"}`. Read only the relevant topics and examples.

## What can I do?

| Topic | Choose it for | Example |
|---|---|---|
| `core` | Centered primitives, unions, cuts, intersections and the capability index | [Bracket](examples/bracket.iforge) |
| `parameters` | Editable dimensions, derived expressions, dependencies, incremental rebuilds and checkpoints | [Plate](examples/plate.iforge) |
| `profiles` | Named/relative datums, interface alignment; extrude, revolve, multi-hole loft and sweep | [Rotor](examples/guided-rotor.iforge), [elbow](examples/tapered-elbow.iforge), [loft](examples/twin-reducer.iforge) |
| `sketches` | Constraints, dimensions, arcs, ellipses, projected references, rigid groups, nested regions and draft diagnostics | [Projection](examples/elliptic-aperture.iforge), [sector](examples/sketch-sector.iforge) |
| `features` | Machine holes, counterbores, countersinks, slots and pockets; shell, fillet or chamfer | [Insert](examples/machined-insert.iforge), [tray](examples/shell-tray.iforge) |
| `patterns` | Linear, rectangular and radial arrays; move, rotate, mirror and align | [Flange](examples/flange.iforge) |
| `selectors` | Select edges and faces by geometry, direction, dimensions or edge history | [Cover](examples/projected-cover.iforge) |
| `scene` | World/object frames, datums, dependencies, definition interfaces, anchors and assembly relationships | [Agent reference](docs/Agent.md) |
| `assembly` | Reuse definitions, place instances, ground and mate, check poses, free motion and redundancy | [Fixture](examples/fixture.iforge) |
| `motion` | Revolute, prismatic, cylindrical, spherical and planar joints, limits, synchronized drives and sampled interference | [Lever](examples/indexing-lever.iforge), [stage](examples/linear-stage.iforge) |
| `inspection` | Read active or external geometry; recognize features, inspect adjacency, faces, edges and sections; measure active pairs | [Mating plate](examples/mating-plate.iforge) |
| `structure` | Find datums, coaxial segments, hole systems, symmetries, repetitions and local wall thickness | [Mixed mount](examples/mixed-mount.iforge), [shaft](examples/shaft.iforge) |
| `validation` | Check topology, self-intersection, measurement error, warnings, clearance and fixed-pose interference | [Agent reference](docs/Agent.md) |
| `export` | Save editable source, exact STEP/BREP, STL mesh or PNG views of a scene or named solid | [ForgeScript](docs/ForgeScript.md) |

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
- **Read an external model:** call `inspect` with `{"file":"input.step"}` first. For multiple solids select a 1-based `member`; pin repeat reads with `sha256` from `asset.sha256`. Use `query.kind=structure` for layout or `query.kind=features` for individual geometry (**not** `topic=features`, which teaches machining). Follow `next_offset` until null. IDs apply only to the same digest/member or revision/part.
- **Design a mating part:** use `relations` with `detail:true` for evidence, `adjacency` for neighbors and `thickness` for local samples. Check `partial`, `limitations` and `solid_check`. Use verified datums, axes, centers and spans in an independent design with explicit clearance. Do not infer history, fit or global wall minima. External reads never load editable geometry; verify active pairs via `distance` or `interference`.
- **Assemble and test:** declaring any `instance` makes all parts definitions. Select by instance name. Inspect `assembly` for world poses, DOF, drift, redundant mates and joint coordinates. Use `motion` with explicit `pairs` to check discrete poses; no pairs means unchecked. Review `first_issue` and `failed_ranges`. Sampling never commits or proves continuous clearance. Rebuild and verify a desired pose before export.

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
- Check `isError`, `valid` when present, dimensions, volume and `validation` warnings. Use full-precision `structuredContent` or CLI `--json`, not rounded text or previews. Failed builds preserve the last commit. Fix the reported cause before retrying. `tx` checkpoint/rollback require `tag`; undo/reset omit it. Reset clears the session, not disk files.
- `.iforge` always saves the whole source. Only geometry and previews honor `part`. Re-export `stale` paths as needed. On `E_EXPORT` check `revision`, `state_changed`, `exports` and `failures`: the model may have committed. Retry only failed targets with `export` in the same session; on CLI reopen the saved revision or reproduce its inputs and overrides.

For detailed constraints and request examples see [ForgeScript](docs/ForgeScript.md), [grammar](grammar/ForgeScript.ebnf), [Agent protocol](docs/Agent.md) and [examples](examples/). Use supported ForgeScript operations, not arbitrary Python or FCStd editing.

### Check coordinate space before reuse

Use `datum(...,space=part,owner=pin)` for definition interfaces, `space=instance,owner=pin_a` for occurrence-local interfaces, and `space=world` for world targets. Use perpendicular axis names or triples for datum, sketch and section directions (`u=y,v=z`); positions need coordinates. On type mismatch check `error.argument` for expected/actual and an example. Inspect `datum_warnings` even on success. No warning changes the geometry. Use `inspect` with `{"kind":"datums","name":"tip","instance":"pin_a"}` inside `query` for a verified solved projection; follow `{"kind":"dependencies","name":"tip"}` to review owners and consumers. Never infer a world pose from a draft sketch's legacy `world` alias (use `definition`) or an ungrounded placement seed. For a committed sketch use `{"kind":"sketch","name":"s","instance":"installed"}` and check `projection.status` before reading `points.*.solved_world`. Never combine instance with draft code or file.

### Bind geometry by source rule

Start with `{"kind":"interfaces","definition":"housing","mode":"compact","type":"cylinder","axis":"z"}` inside `query` (active definition only, not an instance). Filter planes by `normal`, cylinders by `radius`, or omit filters. Omit `mode` for full evidence. Filtering does not change broad rule uniqueness. Confirm intent before using `entries[].forge_script` as a `let` expression. Never copy world-space `scene` selectors or face IDs. Use `datum_plane(housing,faces(normal=z),u=x)` or `datum_axis(housing,faces(axis=z,radius=bore_d/2))`; give perpendicular `u` when clocking matters. Review `binding` and solved projections via `datums`. A unique match is revision evidence, not topology identity. On `E_SELECTION` refine the definition-space rule, never pick the first candidate. See [bound interfaces](examples/bound_interfaces.iforge).
