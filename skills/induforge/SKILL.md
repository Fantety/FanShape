---
name: induforge
description: Use InduForge ForgeScript and its MCP/CLI interface to create, validate, inspect, modify, and export precise parametric mechanical solids. Use when an Agent needs deterministic B-Rep CAD without a GUI; do not use for assemblies, multi-loop sketches, FCStd editing, or arbitrary Python.
---

# InduForge Agent Skill

InduForge is a headless, transactional CAD engine. The `.iforge` source is authoritative; STEP/BREP are exact B-Rep exports, while STL/PNG are derived previews.

## Workflow

1. Write a compact ForgeScript design with `param`, `let`, and `part`.
2. Call `eval` once with `code` or `file`; include `out` only for requested artifacts.
3. Read `structuredContent` and check `valid`, `parts`, volume, size, and any `error`.
4. Use `inspect` for summaries, `lint`, edge candidates, distance, section, or topic docs.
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

## Constraint sketches

Name each sketch with `let`. Check a draft with `inspect` and `query={"kind":"sketch","name":"s","code":"let s=sketch([pt(o,0,0)],[scircle(c,o,4)],[fix(o,0,0),radius(c,5)])"}`. Omit code to inspect a committed sketch. This query never commits. Inspect `ready`, `dof`, `movable`, `equations` and `profile_error` before building. The initial coordinates and radii only seed the solver. Require one fully constrained closed contour for extrude, revolve or pocket. Explicit sketch frames work with extrude only. See the sketch-bracket and sketch-slot examples.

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

For syntax details request `inspect` with `topic` set to `core`, `profiles`, `sketches`, `features`, `selectors`, `patterns`, `parameters`, `validation`, or `export`. If an operation is unsupported, do not emit arbitrary FreeCAD/Python; redesign with supported ForgeScript primitives or report the boundary.
