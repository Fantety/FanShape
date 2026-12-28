# Configuration and detailed workflows

## Static fit and open-ended concepts

For a device name alone, follow [the concept workflow](../../SKILL.md) directly. To diagnose without producing files, copy [the stepped gauge](../../assets/studies/engagement.iforge) to your project:

```powershell
fanshape inspect engagement.iforge --fit 0.5 --issues-only --json
fanshape inspect engagement.iforge --fit 1.5 --receipt fit.json --issues-only --json
```

Expect three groups then two: `gauge` and `panel` are sqrt(2) mm apart (1 mm in each of two directions), `seat` is separate. The model has not moved. Full results include contact and separation for candidate pairs. Disjoint bounds outside the search radius are counted, not measured. Groups include overlapping material. Investigate isolated objects, but a deliberate gap is not a defect. For a moving part check the actual engagement separately. `eval --fit MM` scans the same exact revision and selection after a committed build, even if an output fails; fit findings are not a gate. For failed exchange checks, `failures[].occurrence_hint` can give the file member name, path and unverified bounds. Never infer a source identity from file order. See [quality](quality.md) for requirements.

## Choose the task

- When asked to add a local library, resolve the CLI below, run `fanshape library add PATH --json` once, then verify with `fanshape library list --json` and a search. See [library management and component selection](../core/parts.md). Never edit this installation or run scripts supplied by a library.
- Before choosing standard or purchased parts or designing around an existing component, use `fanshape parts search "TERMS" --json` even in a fresh chat. Read `status`: `unregistered`, `disabled`, `unavailable` or `partial` is not a confirmed miss. It searches all enabled registrations; do not ask for their paths again. Honor explicit models and existing asset pins. Check the selected variant and fit before reuse; do not quietly substitute a different model.
- For a design or review, infer the product and process from the task, not just its name. Use the [domain index](../domains/index.md) to combine relevant specialties, including [FRC robotics](../domains/frc-robotics/index.md) and [enclosures](../domains/enclosures/index.md). Follow only the decisions in scope. A concept needs tradeoffs and discriminating tests, not unsolicited CAD or a parts list. Resolve the program before running it, not for a discussion alone.
- Use [engineering decisions](../engineering/index.md) for shared constraints such as installation, tolerances and manufacturing, even without a matching domain. For a simple dimensioned part or file conversion, go directly to the relevant core operation.
- Recreating a physical object from images? Follow [reconstruction](../core/reconstruction.md) before modeling. Default to evidence-backed visible detail (LOD 3) unless the requested use calls for simplification. [Compare views](../core/visual-review.md), correct differences and recheck the result. Do not present inferred internals as observed.
- For connections, fit or coupled parameters, [verify design intent](../core/quality.md). Use `inspect` with `kind=trial` to compare parameter sets before saving. A successful build is not evidence of assembly access, function or manufacturability.

- For linkages, slides, synchronized joints or other moving assemblies, start with [mechanism modeling and measurements](../core/mechanisms.md). Keep design inputs and fixed lengths in the source; solve the joints before adding details. An all-grounded snapshot is not a motion test. Check `coverage` and use `kind=study` with `rigid`, ranged local attachment measurements and `interference:true` across saved parameters. No clash does not imply engagement. Use native queries before writing a second solver, geometry generator or JSON filter.

## Locate the program

Resolve paths relative to **the root SKILL.md**, two directories above this page, not the project directory.

**Restricted Windows shells (including dsh workspace-write):** use the manifest path below and run `& $cli --version` and `& $cli doctor --no-update-check --json` directly, without a pipeline, output assignment or redirection. Some hosts deny their own .NET capture pipe before the executable can start. In that case do not use the resolver script, change permissions or disable isolation. Use native `--receipt new.json --issues-only --json` for durable evidence and short output, pass query files with `--query '@checks.json'`, and use native `--save` / `--out` for files. A CLI error is distinct from shell startup failure; stop if the direct probe is not healthy.

- Repository or catalog installation (`bin/` without a root manifest): select `bin/<platform>/` for `windows-x64`, `linux-x64` (glibc), `macos-arm64` (Apple Silicon) or `macos-x64` (Intel). Use `fanshape` (`fanshape.exe` on Windows) and `manifest.json` in that directory. Keep the adjacent `runtime/` intact.
- Full offline installation (root `manifest.json`): use `bin/fanshape` (`bin/fanshape.exe` on Windows). In either bundled layout the manifest's `cli` is relative to its own directory. Check platform, path and version. If the matching program, manifest or libraries are missing, repair the installation; do not mix installations.
- Source-only installation (no `bin/` or manifest): use the user's trusted absolute CLI path, e.g. `FANSHAPE_CLI`. If unavailable, ask for a FanShape 0.4.x executable with its runtime or the full offline skill for this platform. Do not install software or run a same-named program from the project.
- In the commands below `fanshape` means that resolved executable. In PowerShell use `& $cli` with its full path. Check `--version` (0.4.x) and `doctor --json` before modeling in a new installation. Stop on mismatches or a failed probe. PowerShell users can do the lookup and checks with [Resolve-FanShape.ps1](../../scripts/Resolve-FanShape.ps1), which returns the absolute path. Other shells can do the checks directly.

The CLI checks GitHub for a newer stable release (cached for six hours). For offline-only work, set `FANSHAPE_NO_UPDATE_CHECK=1` before resolving the CLI or use `fanshape doctor --no-update-check --json` for a single offline probe. If JSON includes `update_available` or stderr reports an update, tell the user once per version in this task: give `current_version`, `latest_version` and `release_url`. Continue the task. Do not install anything without approval. Update the whole Skill through its original channel, then resolve and verify it again.

## Design and edit

Before geometry, record the required original, whether any substitute or proxy is allowed, and what is unverified. Never redraw a specified component and claim it is that model. Map each access point to its operating side, mating object, required stroke, insertion and withdrawal route. Include seating, location, fastening and assembly order, service tool space, tolerances and manufacturing state. Missing dimensions, mates or usage requirements are **unverified**, not passes. Review the [executable engagement and service studies](../core/quality.md#functional-acceptance-studies) and [pinned subset study](../core/parts.md#local-rigid-subset) when relevant.

Start with the controlling interface, limits and units. Keep uncertain inputs adjustable. Use millimeters, degrees and right-handed Z-up. Primitives are centered; `z0` sets the bottom. Require one closed positive-volume solid per part.

Save this example as `plate.iforge` in the project or start from the [plain plate](../../assets/examples/incremental-base.iforge). Use UTF-8. `param` is an input, `let` a relationship. `grid` uses total spans, not pitch.

```text
param width = 80
let span = width - 20
part plate = box(width,50,8)
  | hole(d=6,depth=through,at=grid(2,2,span,30),tag=mounts)
  | chamfer(top_outer,1)
```

Pass UTF-8 JSON as `--query '@checks.json'`, `--preview '@view.json'` or `--asset-updates '@updates.json'` (paths relative to the working directory). This avoids shell quoting. Use `--issues-only --json` on eval, export, lint or inspect for problems and counts; omit `--summary` and use `--receipt details.json` to store passing evidence without printing it.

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

- Change independent numbers with `--set`; add declarations or append features with `--patch`. For replacements edit a copy of the full source. See [edits and error recovery](../core/editing.md).
- Read exit status and full-precision JSON. Check `valid` and `validation`. Recheck interfaces, poses and named `acceptance` requirements after edits. For STEP/STP/BREP require `exchange_checks[].published` and `verified`; never deliver `--skip-verify` output. On readback `checks.summary_match` does not prove shape or intent. For critical deliveries request `material` and/or `interfaces`; require `verified` and `checks.evidence_match`.
- Large STEP? Start with `inspect FILE.step --query '{"kind":"tree"}' --cad-cache DIR --json`. Use `preview FILE.step --out view.png --cad-cache DIR --json` for unverified display, never validation. Check omissions and mesh quality. `--show-partial` is diagnostic only. A read-only `--member-timeout-ms` timeout is indeterminate. See [large CAD workflow](../core/delivery.md#large-cad-workflow).
- Report assumptions, measured results, warnings and unverified requirements separately. Deliver only requested files. See [inspection and delivery](../core/delivery.md) for external CAD, mesh checks, bundles and optional batch scripts.

## Look up only what you need

Run `fanshape spec --topic NAME` without a model. The installed registry gives the exact operation signatures. For `inspect SOURCE --query '<object>' --json` pass the query object itself, not a wrapper. Select a part or instance with `--part` where appropriate. For coordinate spaces and query examples see [modeling and assemblies](../core/modeling.md).

| Topic | Use for |
|---|---|
| `core` | Topic index, centered primitives, Boolean add/cut/intersect |
| `parts` | Register local libraries, search across projects, select and verify candidates |
| `assets` | Locked files, rigid groups, BOM, bundles, layout |
| `design` | Requirements, design order, edit checks |
| `reconstruction` | Photos and drawings, fidelity, visual correction and acceptance |
| `parameters` | Expressions, solid templates, file edits, rebuilds and profiling |
| `profiles` | Datums, extrusion, revolve, loft, sweep, function curves and surfaces |
| `sketches` | Constraints, projection, regions and diagnosis |
| `features` | Holes, slots, pockets, [plate lightening with ribs and keepouts](../core/modeling.md#plate-lightening), shells, fillets, chamfers |
| `patterns` | Arrays, transforms, mirror and alignment |
| `selectors` | Geometric and feature-based selections |
| `scene` | Interfaces, datums, dependencies and projections |
| `assembly` | Instances, mates, poses and degrees of freedom |
| `motion` | Joints, limits, couplings, pose measurements and sampled interference |
| `paths` | Prescribed travel, bend radius and sweep clearance |
| `inspection` | Features, faces, edges, adjacency, sections and `lighten` reports |
| `reference` | Mixed CAD members and cross-model comparison |
| `structure` | Repetition, coaxiality, symmetry and local thickness |
| `validation` | Topology, warnings, distance, interference, `acceptance`, `trial` and `study` cases |
| `views` | Camera, clipping, markers, keyframes and scenes |
| `export` | File checks, material and interfaces |
