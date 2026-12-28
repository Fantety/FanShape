---
name: fanshape
description: Design, review, edit and verify parametric mechanical parts and assemblies with FanShape ForgeScript (.iforge). Add, manage and search persistent local CAD parts libraries and reuse components across projects. For mechanisms, enclosures, manufacturing, sketches, reference reconstruction, fit, motion, STEP/STP/BREP, mesh and preview delivery.
---

# FanShape

Use the bundled **local CLI** and keep editable UTF-8 `.iforge` as the authority. Work outside the installation. Never replace a requested original with a redraw. Establish sources, tolerances, assembly, access, operation and withdrawal needs. Mark unknowns unverified. Millimeters, degrees, right-handed Z-up.

Set `$cli` relative to this Skill: offline `bin/fanshape.exe` (Unix: `bin/fanshape`), catalog `bin/<platform>/` instead. Match manifest, platform and version 0.4.x. Source-only: trusted `FANSHAPE_CLI`. Probe once: `& $cli --version` and `& $cli doctor --no-update-check --json`. Stop on failure. Restricted Windows: invoke directly, no capture, pipe or redirection. Offline `FANSHAPE_NO_UPDATE_CHECK=1`. Report `update_available` versions and release URL once; don't install without approval.

## Modeling from a short request

When asked to model a device without dimensions, deliver an editable concept now. State plausible scale and assumptions; ask only for blocking inputs. **Start writing the actual design, not scratch experiments, broad spec dumps or a second generator.** **Before the first draft:** use this page and the CLI probe above. Do not enumerate the installation, load the reference index, sample the gallery or read whole topics. If needed, batch only missing signatures in one call: `spec --op 'slot,cone,fillet'`. Open a specific reference later only for an unresolved operation, a design requirement or an error.

- Trace action from input through transmission to output and workpiece; also trace support back to the frame. Include the links, not just end shapes under a cover. Share axis, seating plane, reach and envelope parameters. Derive both sides of each interface. Cut real passages; keep moving parts distinct. Check end position, access and withdrawal.
- Build the whole silhouette with functioning interfaces first. Show how parts mount. Add characteristic profiles, controls, repeated details, edge treatments and coherent colors. Defer expensive decorative threads, helical cuts and hidden internals unless needed; never drop requested geometry. Do not mistake isolated primitives or a glued solid for a mechanism.

```text
param shaft_r=6
let bore=shaft_r+0.2
part sleeve=pipe(10,bore,20)
part axle=cyl(shaft_r,60) | chamfer(top_outer,0.5)
instance supports=place_array(sleeve,[(0,0,-16),(0,0,16)],fixed=true)
instance spindle=place(axle)
mate pose=ground(spindle)
```

`box(w,l,h)`, `cyl(r,h)`, `pipe(ro,ri,h)`, `cone(r1,r2,h)` centered on Z; `at=(x,y,z)` center **or** `z0` bottom. One connected solid per `part`. `| cut(tool)` / `| add(tool)`; `| fillet(vertical,2)`; `| hole(d=5,at=[(0,0)])`. `| rotate(axis=x,angle=90)` around origin then `| move(dx,dy,dz)`. Degrees. For repeated geometry `template tab(w)=box(w,6,4)`. Use distinct definition and instance names. If using instances, place every part, e.g. `instance a=place(tab_part,at=(0,8,0),axis=z,angle=30)`. Do not double the offsets. Grounding fixes a snapshot, not a joint.

For a static assembly run **once** with the outputs together. For multiple angles use a single build as below, not a shell loop. Use new paths. Optional `--preview '@view.json'` e.g. `{"colors":{"def:sleeve":[64,115,154],"spindle":[188,145,75]},"labels":false}`.

```powershell
& $cli eval model.iforge --fit 0.5 --out model.step --out preview.png --out side.png --view iso,right --receipt checks.json --issues-only --json
```

Name one view per PNG (skip other formats), or share one. For different custom cameras repeat `--preview` once per PNG instead of naming views. Keep `--issues-only --json` on subsequent runs, including preview exports. Inspect the saved full receipt only for a specific missing detail. Review `fit.pairs` (penetration/uncertainty), `fit.resolved` and disconnected `fit.groups`. Gap is a grouping radius in mm, not clearance. Fix unintended collisions, missing mounts and broken links; inspect the image. Recheck edits. Fit is diagnostic, **not** a publication gate. Readback `verified` + `published` checks exchange summaries only. Never deliver `--skip-verify`. Use `--against` for stronger checks; separate findings from unverified function.

## Dimensioned or moving designs

For parameter studies or multiple poses, go straight to [the batch recipe](references/core/mechanisms.md#quick-path-for-fully-dimensioned-geometry): `inspect model.iforge --query '@study.json' --steps . --receipt checks.json --table motion.csv --issues-only --json`. Discrete samples never prove continuous clearance.

## Other tasks

Before choosing purchased parts use `parts search`; distinguish unavailable libraries from misses. Use `library add` only on request and confirm with `library list`. [Workflow index](references/core/workflows.md): CAD reuse, `--cad-cache`, editing (`--patch`), constraints, functional checks, reconstruction, delivery. [Modeling / lighten](references/core/modeling.md) · [Engineering](references/engineering/index.md) · [Domains](references/domains/index.md).
