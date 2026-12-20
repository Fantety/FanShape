---
name: induforge
description: Use InduForge ForgeScript and its MCP/CLI interface to create, validate, inspect, modify, and export precise parametric mechanical solids, assemblies and sampled joint motion. Use when an Agent needs deterministic B-Rep CAD without a GUI; do not use for dynamics, continuous collision certification, external model editing, FCStd editing, or arbitrary Python.
---

# InduForge Agent Skill

InduForge is a headless, transactional CAD engine. The `.iforge` source is authoritative; STEP/BREP are exact B-Rep exports, while STL/PNG are derived previews.

## Run the bundled CLI

Resolve `$skill` to the absolute directory of **this SKILL.md**, not the shell working directory. Read `manifest.json` and use its relative `cli` path: `bin/induforge.exe` on Windows x64, `bin/induforge` on Linux x64 (glibc) and macOS (Intel or Apple Silicon). Never use an unrelated global CLI on PATH. Keep the complete runtime beside the executable. No build, SDK, separate CLI install or MCP setup is needed.

Linux / macOS:

```sh
skill='/absolute/path/to/induforge'
cli="$skill/bin/induforge"
"$cli" doctor --json
"$cli" spec --topic features
"$cli" eval "$skill/examples/plate.iforge" --set width=160 --save plate-v2.iforge --out plate-v2.step --out plate-v2.png --json
"$cli" inspect plate-v2.iforge --json
"$cli" lint plate-v2.iforge --json
```

Windows:

```powershell
$skill = Split-Path -LiteralPath 'C:\absolute\path\to\induforge\SKILL.md'
$cli = Join-Path $skill 'bin\induforge.exe'
& $cli doctor --json
& $cli spec --topic features
& $cli eval (Join-Path $skill 'examples\plate.iforge') --set width=160 --save plate-v2.iforge --out plate-v2.step --out plate-v2.png --json
& $cli inspect plate-v2.iforge --json
& $cli lint plate-v2.iforge --json
```

- Run in the user's writable project directory. Do not write into the skill. Choose fresh output names unless replacement was requested. The commands above illustrate a plate task, not a required startup sequence.
- Each CLI call starts a new session. Save an editable `.iforge` and pass it back on later calls. Check the exit code and JSON result. For live state, checkpoints and rollback, use the same MCP stdio session (`$cli` with argument `mcp`); pass absolute file paths.
- Read [ForgeScript](docs/ForgeScript.md), [grammar](grammar/ForgeScript.ebnf), [examples](examples/) or [Agent protocol](docs/Agent.md) as needed. `verify.ps1` optionally verifies an unpacked release with PowerShell. The source archive is separate.
- In the portable distribution only, `manifest.json` declares `kind: portable` and the CLI is `induforge` or `induforge.exe` next to this file. If neither layout is present, this is a source template or incomplete installation: request the complete skill, not a separate executable.

## MCP workflow

1. Write a compact ForgeScript design with `param`, `let`, and `part`.
2. Call `eval` once with `code` or `file`; include `out` only for requested artifacts.
3. Read `structuredContent` and check `valid`, `parts`, volume, size, and any `error`.
4. Use `inspect` for summaries, `lint`, edge/face candidates, distance, interference, joint sampling, section, or topic docs.
5. Use `eval` with only `set` for parameter iterations. Re-export artifacts after a revision; earlier outputs are reported as `stale`.
6. Use `tx` before risky edits if a named rollback point is useful.
7. Use `export` for independent output requests.

## Tool contract

Only four top-level tools exist: `eval`, `inspect`, `tx`, and `export`. The server uses MCP stdio. `eval` accepts `code` or `file` (mutually exclusive), optional numeric `set`, `out`, `view`, `size`, and `part`. Output extensions are `.iforge`, `.step`, `.stp`, `.brep`, `.stl`, and `.png`.

A failed candidate leaves the last committed design intact. An `E_EXPORT` can follow a successful commit. In that case retry only the failed paths with `export`. Treat `state_changed: false` and the reported revision as authoritative. Do not retry the same failed operation blindly; use the line, feature, reason, suggestion, and inspect output to revise the design.

## Modeling rules

- Millimetres, degrees, right-handed coordinates, Z-up.
- Prefer semantic selectors such as `vertical`, `top_outer`, `edges(axis=z,length>20)`, and `edges(from=mounts)`. Never depend on `Edge17` between revisions.
- Use `through` for through holes. Use explicit `cut` for an opening or notch that leaves the stock boundary.
- Keep patterns bounded; the engine limits source size, geometry operation depth, pattern count, outputs, and PNG size.
- Preserve parameter names and source comments so later `set` operations remain stable. Specify explicit output paths. `set` replaces the entire selected parameter expression with a numeric literal. Put dependent formulas in `let`.

## Static assemblies

- Request `inspect` with `topic=assembly`. Declare each `part` once. Add `instance base=place(plate)` and `mate anchor=ground(base)`. Any instance switches *all* parts to definitions only. Query and export using instance names, not definition names. See [fixture](examples/fixture.iforge).
- Use local points and directions tied to parameters. `mate_axis` and `mate_parallel` align directions; `mate_plane` opposes normals. `flip=true` reverses that convention. `mate_offset` measures B minus A along A's local direction without aligning. `mate_point` and `mate_angle` drive point coincidence and included angle. Never store face numbers.
- Read `query={"kind":"assembly"}` for world poses, `dof` (includes `drift_dof`), `redundant` and per-mate rank and residuals. `part` focuses on an instance. Add a ground per floating component if required. Verify critical pairs with `interference` separately. With `set`, check `rebuilt` (definitions) and `assembly.changed_instances`. Inspect `error.assembly.mates` on failure; non-convergence alone is not proof of a conflict.

- PNG and STEP color visible names before filtering, including separate instances of one definition. Match `instances[name].color_rgb` to the assembly summary's `#RRGGBB`. Use names, not colors, for selection. BREP/STL do not store these styles.

## Sample joint motion

- Ask for `topic=motion`. Use `mate hinge=revolute(base,arm,angle=swing,angle_limit=[-30,120])` or `prismatic`, `cylindrical`, `spherical`, `planar`. `fa` and `fb` are local datums, not world axes. Get coordinate names, values and limits from `assembly` → `mates` → joint name → `joint.coordinates`.
- With [indexing lever](examples/indexing-lever.iforge) loaded, inspect `{"query":{"kind":"motion","duration":2,"steps":9,"drives":[{"joint":"hinge","coordinate":"angle","from":0,"to":120}],"instances":["arm"],"pairs":[["arm","stop"]]}}`. For the [linear stage](examples/linear-stage.iforge) drive `slide.travel` in mm; use `rate` per second instead of `to` for constant speed. Multiple drives run together.
- Check `counts`, `first_issue`, `failed_ranges`, per-frame `dof` and pair states. No pairs means unchecked. Never infer continuous clearance from discrete samples. Sampling never commits. To export a pose, `eval` its parameters and verify first.

## Constraint sketches

Name each sketch with `let`. Check a draft with `inspect` and `query={"kind":"sketch","name":"s","code":"let s=sketch([pt(o,0,0)],[scircle(c,o,4)],[fix(o,0,0),radius(c,5)])"}`. Omit code to inspect a committed sketch. This query never commits. Read `ready`, `dof`, `movable`, `equations` and `profile_error` from `structuredContent`. Use fully constrained boundaries. Even-depth contours are material, immediate child loops are holes. When multiple regions exist inspect `regions` and select `region(s,outerCurveId)`. Use a construction segment for symmetry axes. Named `datum(origin,u,v)` frames can place sketches for extrude or loft. See sketch-bracket and sketch-slot.

- `arc_length(id,value)` drives a positive length in mm along a `sarc` from start to end, CCW unless `clockwise=true`. Check `length` and `sweep_deg`, not just the chord. Full circles use `scircle`.
- `ellipse(major,minor,angle=0)` uses semi-axes in mm and degrees. In `sellipse(id,center,axis,initial)` or `selliptic_arc(id,a,b,center,axis,initial,clockwise=false)`, center and axis are point IDs. Drive `major_radius`, `minor_radius` and `direction(center,axis,angle)`. `initial` seeds only the minor radius. Elliptic arcs use eccentric anomaly, not polar angles; check `sweep_param_deg`. See [lug](examples/elliptic-lug.iforge).
- For read-only construction geometry use `references=[project(id,layout,member),project_boundary(prefix,layout,curve),project_edge(rim,partName,edges(type=circle,from=port,z=0))]`. Project a solved point/line/circle/ellipse/arc, one loop (`prefix_originalID`), or a unique analytic line, circle or ellipse edge including arcs. Use `id_a`, `id_b`, `id_center`, `id_axis` as applicable. Oblique circles become ellipses; edge-on projections collapse. `equal_axes` follows both radii through zero tilt, not orientation. See [aperture](examples/elliptic-aperture.iforge). No instance poses, external files or persistent edge numbers. Check `projected` in sketch diagnostics and `sketch_solve` on edits. See [projected cover](examples/projected-cover.iforge).
- Initial coordinates and radii are seeds except in `rigid([arm,bore])`, which preserves the specified points and curves as a shape, including listed radii. Include two distinct point positions. Fix one point and drive `direction` to remove the group's three free DOF. Leave a moving endpoint outside the group. See `examples/sketch-sector.iforge`.

## Sections and read-only inspection

- `adjacency` returns elliptic edges with `center`, `axis`, `major_direction`, both semi-axis radii and the parameter interval. Use `edges(type=ellipse,major_radius=28,minor_radius<20,z=7)` for local semantic selection. See [matching fixture](examples/elliptic-fixture.iforge) for a measured plate, a bushing and four shared locator instances; set `lift=12` for an exploded view.
- Use `sweep(profile,path([start,line(end),arc(mid,end)]),xdir=(0,0,1))` for a tangent spine and local XY section. Instead of initial `xdir`, `guide=path(...)` projects the vector between equal arc-length fractions onto the normal plane for local X. Add `twist=90` for signed total rotation (±1440°). `path([...],closed=true)` needs an explicit tangent return, matching final frame and one fixed profile. See [rotor](examples/guided-rotor.iforge).
- To vary a section along an open path, use `sweep([station(rect(8,4),0),station(rect(5,2),1)],spine,smooth=true)`. Supply 2–32 increasing arc-length fractions including 0 and 1. Keep matching start, traversal, edges and arc spans; apply loft hole rules to each station. `smooth` eases local shape changes, not twist. Check intermediate sections and both openings. See [tapered elbow](examples/tapered-elbow.iforge).
- For 2–32 independently positioned sections use `loft([section(circle(5)),section(circle(3),origin=(0,0,8))],ruled=true)`. See reducer.
- For uniform walls use `| shell(t,open=top)` (inward, keeps outer walls) or `| shell(t,open=[top,bottom],side=outward)` (keeps the cavity). Positive mm, intersecting joins. Named openings are unique world extreme planes. Use `faces(normal=(0,0,-1))` or `faces(type=plane,axis=z,unique=false)` for all matches. Verify clearance with `interference`. See `examples/shell-tray.iforge`.
- Each loft section needs the same number of holes. One matches automatically; multiple match by identical local curve ID sets. Otherwise specify `section(s,holes=[a,b])` on **every** section: one curve ID per inner loop, same passage order. Never infer order from face indices. Check both caps (`wires=1+hole count`); for crossing or breakout, fix correspondence and try `ruled=true`. See `examples/twin-reducer.iforge`.
- Query `{"kind":"faces","type":"plane","normal":[0,0,1],"unique":true}`. Filter by surface type, radius, centroid coordinates, area, wires or axis. Never persist numeric face IDs across edits. Query `{"kind":"interference","a":"base","b":"pin"}` for fixed-pose distance and common volume. Do not infer motion safety.
- For mating design start with `{"file":"input.step","query":{"kind":"structure"}}`; use `features` for individual features. For multiple solids omit `query` to list members, then specify a 1-based `member`. Pass `asset.sha256` as `sha256` to pin subsequent reads. No import, writeback or file dependency. Use `part` instead of `file` for an active design.
- Check `partial`, `limitations` and `candidates`. Use only verified dimensions. For per-hole world centers, local offsets and evidence request `{"kind":"relations","type":"hole_system","detail":true}`. Follow `next_offset`, filter by `id` in the same scope. For arrays retain phase, axis and datum; `grid` expects spans, not pitches. For shafts use the actual segment range, not overall length. Use explicit radial clearance and check alignment and interference after modeling independently.
- `{"kind":"structure","mode":"full"}` also checks whole-solid symmetry and measures local wall samples. A feature group can be symmetric while the part is not: check `solid_check`. Use `{"kind":"thickness","samples":64}` or remeasure a returned `face` + `point` without `samples`. This is the first continuous material interval along the inward normal, **not** a global thickness guarantee. See `topic=structure` and [mixed mount](examples/mixed-mount.iforge).
- Filter `features` by `type` (`hole`, `slot`, `pocket`, `step`, `boss`, `pattern`, `plane`, `cylinder`). Optional `subtype` matches the returned `kind` within a type, before `unique` and paging. Example: `{"kind":"features","type":"slot","subtype":"obround","unique":true,"detail":true}`. Slot `length` includes both caps; use `centers` for travel and `width` for a mating pin. Closed cuts return `evidence.contour` in world coordinates with detail enabled.
- A `counterbore` or `countersink` counts once. `diameter` is the small bore, `depth` is total, `termination` is through/blind. Use `recess_diameter` for cbore/csink, `recess_depth` for cbdepth, and `angle_deg` for the included angle. Check pattern `hole_kind`. Do not infer history. Use `detail:true` for evidence. An uncertain cylinder is not a confirmed bore. Follow `next_offset` until null. Query `{"kind":"adjacency","face":3}` for the direct neighbors of a measured face in the same scope. IDs expire on rebuild. `topic=inspection` describes fields and limits.
- Use full precision `structuredContent` or CLI `--json`, not rounded text. Reuse measured `datum` origin/u/v, hole start/end, diameter and pattern centers in a new design, then recheck positions. Never assume the centroid lies in material, or that an array starts at angle zero. See [mating plate](examples/mating-plate.iforge).

## Compact example

```text
param od = 100
param t = 12
param pcd = 76
part flange = cyl(d=od,h=t)
  | hole(d=8,at=radial(6,r=pcd/2),tag=bolts)
  | hole(d=40,depth=through)
  | chamfer(top_outer,1)
```

For syntax details request `inspect` with `topic` set to `core`, `profiles`, `sketches`, `assembly`, `motion`, `features` (modeling), `inspection` (read-only queries), `structure` (relations and local wall measurements), `selectors`, `patterns`, `parameters`, `validation`, or `export`. If an operation is unsupported, do not emit arbitrary FreeCAD/Python; redesign with supported ForgeScript primitives or report the boundary.
