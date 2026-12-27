---
name: fanshape
description: Create, edit and verify local parametric mechanical parts and assemblies with FanShape ForgeScript (.iforge). Use for FRC robot mechanism design and review, reconstructing objects from photos, dimensioned drawings or product screenshots, machining, constrained sketches, fit and motion checks, STEP/STP/BREP inspection, or CAD, mesh and preview delivery.
---

# FanShape

Use the local FanShape CLI. Work in a writable project, not inside the installation. Keep the editable `.iforge` as the design source. Do not overwrite the input or previous deliverables.

## Locate the program

Resolve paths relative to **this SKILL.md**, not the project directory.

- Full offline installation: use `bin/fanshape` (`bin/fanshape.exe` on Windows). Check `manifest.json` at the skill root: its `cli` must match that relative path, and the executable version must match the manifest. A missing binary, manifest or runtime in a bundled installation means the installation needs repair; do not mix installations.
- Source-only installation (no `bin/` or manifest): use the user's trusted absolute CLI path, e.g. `FANSHAPE_CLI`. If unavailable, ask for a FanShape 0.3.x executable with its runtime or the full offline skill for this platform. Do not install software or run a same-named program from the project.
- In the commands below `fanshape` means that resolved executable. In PowerShell use `& $cli` with its full path. Check `--version` (0.3.x) and `doctor --json` before modeling in a new installation. Stop on mismatches or a failed probe. PowerShell users can do the lookup and checks with [Resolve-FanShape.ps1](scripts/Resolve-FanShape.ps1), which returns the absolute path. Other shells can do the checks directly.

## Choose the task

- For FIRST Robotics Competition (FRC) mechanisms, start with the [FRC design guide](references/frc/index.md) and read only the relevant topics. Before selecting hardware, check for a user-provided or project-local `FRC_Parts_Library`; it is optional and stays external.
- Recreating a physical object from images? Follow [reconstruction](references/reconstruction.md) before modeling. Default to evidence-backed visible detail (LOD 3) unless the requested use calls for simplification. [Compare views](references/visual-review.md), correct differences and recheck the result.
- For connections, fit or coupled parameters, [verify design intent](references/quality.md). Use `inspect` with `kind=trial` to compare parameter sets before saving. For a simple original part, check the stated dimensions and build without a reconstruction checklist.

## Design and edit

Start with the controlling interface, limits and units. Keep uncertain inputs adjustable. Use millimeters, degrees and right-handed Z-up. Primitives are centered; `z0` sets the bottom. Require one closed positive-volume solid per part.

Save this example as `plate.iforge` in the project or start from the [plain plate](assets/examples/incremental-base.iforge). Use UTF-8. `param` is an input, `let` a relationship. `grid` uses total spans, not pitch.

```text
param width = 80
let span = width - 20
part plate = box(width,50,8)
  | hole(d=6,depth=through,at=grid(2,2,span,30),tag=mounts)
  | chamfer(top_outer,1)
```

Each invocation starts fresh. Use new names and `--no-overwrite` for every saved edit or export. Check `eval --help` for this flag on a source-only installation; if missing, ask for a compatible CLI rather than dropping protection. Reopen the last verified file to undo a change. Run from the project directory:

```sh
fanshape eval plate.iforge --json
fanshape eval plate.iforge --set width=100 --save wide.iforge --no-overwrite --json
fanshape eval wide.iforge --patch 'extend plate | hole(d=8)' --save drilled.iforge --no-overwrite --json
fanshape inspect drilled.iforge --query '{"kind":"source","name":"plate"}' --json
fanshape lint drilled.iforge --json
fanshape export drilled.iforge --out drilled.step --no-overwrite --json
fanshape inspect drilled.step --against drilled.iforge --json
```

- Change independent numbers with `--set`; add declarations or append features with `--patch`. For replacements edit a copy of the full source. See [edits and error recovery](references/editing.md).
- Read exit status and full-precision JSON. Check `valid` and `validation`. Recheck interfaces, poses and named `acceptance` requirements after edits. On readback `checks.summary_match` does not prove shape or intent. For critical deliveries request `material` and/or `interfaces`; require `verified` and `checks.evidence_match`.
- Report assumptions, measured results, warnings and unverified requirements separately. Deliver only requested files. See [inspection and delivery](references/delivery.md) for external CAD, mesh checks, bundles and optional batch scripts.

## Look up only what you need

Run `fanshape spec --topic NAME` without a model. The installed registry gives the exact operation signatures. For `inspect SOURCE --query '<object>' --json` pass the query object itself, not a wrapper. Select a part or instance with `--part` where appropriate. For coordinate spaces and query examples see [modeling and assemblies](references/modeling.md).

| Topic | Use for |
|---|---|
| `core` | Topic index, centered primitives, Boolean add/cut/intersect |
| `assets` | Locked files, rigid groups, BOM, bundles, layout |
| `design` | Requirements, design order, edit checks |
| `reconstruction` | Photos and drawings, fidelity, visual correction and acceptance |
| `parameters` | Expressions, file edits, rebuilds and profiling |
| `profiles` | Datums, extrusion, revolve, loft, sweep, function curves and surfaces |
| `sketches` | Constraints, projection, regions and diagnosis |
| `features` | Holes, slots, pockets, shells, fillets, chamfers |
| `patterns` | Arrays, transforms, mirror and alignment |
| `selectors` | Geometric and feature-based selections |
| `scene` | Interfaces, datums, dependencies and projections |
| `assembly` | Instances, mates, poses and degrees of freedom |
| `motion` | Joints, limits and sampled interference |
| `paths` | Prescribed travel, bend radius and sweep clearance |
| `inspection` | Features, faces, edges, adjacency and sections |
| `reference` | Mixed CAD members and cross-model comparison |
| `structure` | Repetition, coaxiality, symmetry and local thickness |
| `validation` | Topology, warnings, distance and interference |
| `views` | Camera, clipping, markers, keyframes and scenes |
| `export` | File checks, material and interfaces |
