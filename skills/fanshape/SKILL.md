---
name: fanshape
description: Design, review, edit and verify parametric mechanical parts and assemblies with FanShape ForgeScript (.iforge). Add, manage and search persistent local CAD parts libraries and reuse components across projects. For mechanisms, enclosures, manufacturing, sketches, reference reconstruction, fit, motion, STEP/STP/BREP, mesh and preview delivery.
---

# FanShape

Use the bundled **local CLI** and keep editable UTF-8 `.iforge` as the authority. Work outside the installation. Never replace a requested original with a redraw. Establish sources, tolerances, assembly, access, operation and withdrawal needs. Mark unknowns unverified. Millimeters, degrees, right-handed Z-up.

Set `$cli` relative to this Skill: offline `bin/fanshape.exe` (Unix: `bin/fanshape`), catalog `bin/<platform>/` instead. Match manifest, platform and version 0.4.x. Source-only: trusted `FANSHAPE_CLI`. Probe once: `& $cli --version` and `& $cli doctor --no-update-check --json`. Stop on failure. Restricted Windows: invoke directly, no capture, pipe or redirection. Offline `FANSHAPE_NO_UPDATE_CHECK=1`. Report `update_available` versions and release URL once; don't install without approval.

## Modeling from a short request

When asked to model a device without dimensions, deliver an editable concept now. State plausible scale and assumptions; ask only for blocking inputs. **Start writing the actual design, not scratch experiments, broad spec dumps or a second generator.** **Before the first draft:** use this page and the CLI probe above. Do not enumerate the installation, load the reference index, sample the gallery or read whole topics. If needed, batch only missing signatures in one call: `spec --op 'slot,cone,fillet'`. Open a specific reference later only for an unresolved operation, a design requirement or an error.

1. **Design from the work interface outward.** Choose a real architecture. Before drawing, name the input -> coupling/transmission -> output -> load, and how reaction loads return through guides/bearings to the frame. Derive both sides from shared axes, seats and stroke. Model each essential link, including hidden ones. A solid cover, an axle ending against a solid block, a floating clamp or a handle with no working connection is not a solution. Cut actual bores and cavities; show retention, adjustment, mounting and room to operate.
2. **Design the product, not just its envelope.** Give the frame a load-shaped profile, a relieved web or ribs. Turn stepped hubs with shoulders, vary sections, soften exposed transitions. Where applicable, design the operating face as a unit: recess, bezel, through-mounted controls, readable indicators. Relate the outer silhouette to the working axes and leave real material for fasteners. Repeat a few radii and a restrained finish palette. Keep movers separate. Defer decorative helices, not the mechanism. Never drop requested geometry.

```text
param shaft_r=6
let bore=shaft_r+0.2
part sleeve=pipe(10,bore,20)
part axle=cyl(shaft_r,60) | chamfer(top_outer,0.5)
instance supports=place_array(sleeve,[(0,0,-16),(0,0,16)],fixed=true)
instance spindle=place(axle)
mate pose=ground(spindle)
```

`box(w,l,h)`, `cyl(r,h)`, `pipe(ro,ri,h)`, `cone(r1,r2,h)` centered on Z; `at=(x,y,z)` center **or** `z0` bottom. One connected solid per `part`. `| cut(tool)` / `| add(tool)`; `| fillet(vertical,2)` rounds XY corners (XZ panel: `edges(type=line,axis=y)`); `| hole(d=5,at=[(0,0)])`. `| rotate(axis=x,angle=90)` around origin then `| move(dx,dy,dz)`. Degrees. For repeated geometry `template tab(w)=box(w,6,4)`. Use distinct definition and instance names. If using instances, place every part, e.g. `instance a=place(tab_part,at=(0,8,0),axis=z,angle=30)`. Do not double the offsets. Grounding fixes a snapshot, not a joint.

Fast shapes: `revolve(polygon([(6,0),(20,0),(20,4),(10,4),(10,12),(6,12)]))` uses (radius,height); drill this flange from its flat side `| hole(d=4,at=radial(6,15),face=bottom)`. `let pads=[(0,0,12),(72,0,23)]` then `extrude(wrap(pads),6)` gives a tapered link. `extrude(wrap(pads,wall=3),14)` gives a closed belt touching both unequal wheels. Reuse `wrap(pads,offset=7,wall=2)` for a hollow guard. Wall grows outward. Extrusion starts at `z0=0` by default, unlike a centered box. Use 2..64 exposed (x,y,r) disks in convex order. No repeated start.

**Write `interfaces.json` with the design.** Include the work itself: reserve space for a representative workpiece, tool, connector or service operation. If absent from the model use `keepouts` below. If modeled, check its actual engagement at both ends and clearance to nearby movers. Never count a clearance as a grip. Trace contact through seated parts, bound sliding gaps on both sides. Adapt names, world centers and sizes to this design:

```json
{"kind":"acceptance","checks":[{"id":"drive","type":"contact_chain","parts":["shaft","driver","belt","wheel","hub"]},{"id":"running","type":"distance_range","a":"shaft","b":"bush","range":[0.09,0.11]}],"keepouts":[{"id":"work","center":[0,0,60],"shape":{"cylinder":{"axis":"z","radius":20,"height":30}},"minimum":1}]}
```

Keepouts are temporary solids checked against **all** visible bodies, never exported. Also `"shape":{"box":[40,20,15]}`. Reserve the free portion, not a clamped end. Check actual work height, tool access and removal separately. A chain checks adjacent pairs only. Do not turn required grip into a clearance test. Contact anywhere does not prove the right face, torque or travel. Inspect the working region and a second view with covers hidden. `view.json` example: `{"direction":[1,-2,1],"colors":{"def:sleeve":[64,115,154],"spindle":[188,145,75]},"labels":false}`. Use `"hide":["cover"]` in the second file. Use new paths and **one build**:

```powershell
& $cli eval model.iforge --checks '@interfaces.json' --require-pass --fit 0.5 --out model.step --out product.png --out inside.png --preview '@view.json' --preview '@inside.json' --receipt evidence.json --issues-only --json
```

Omit `--checks` and `--require-pass` only when no interface or free-space requirement applies. For drafts omit `--require-pass` to see images despite violations. With it, non-pass blocks design outputs (exit 6); fix the design and rerun, never weaken a check for a pass. Instead of custom cameras, use `--view iso,right` (PNG order) with one style. Keep `--issues-only --json`. Review `acceptance`, `fit.pairs` (penetration/uncertainty), `fit.resolved`, disconnected `fit.groups` and pictures. **One group only means proximity** within the grouping radius. Fit is diagnostic, not a gate. Recheck after edits. Readback `verified` + `published` checks exchange summaries only. Never deliver `--skip-verify`. Use `--against` for stronger checks; separate findings from unverified function.

After the draft, if needed: [complete drive and negative tests](references/core/modeling.md#design-a-working-module).

## Dimensioned or moving designs

For parameter studies or multiple poses, go straight to [the batch recipe](references/core/mechanisms.md#quick-path-for-fully-dimensioned-geometry): `inspect model.iforge --query '@study.json' --steps . --receipt checks.json --table motion.csv --issues-only --json`. Discrete samples never prove continuous clearance.

## Other tasks

Before choosing purchased parts use `parts search`; distinguish unavailable libraries from misses. Use `library add` only on request and confirm with `library list`. [Workflow index](references/core/workflows.md): CAD reuse, `--cad-cache`, editing (`--patch`), constraints, functional checks, reconstruction, delivery. [Modeling / lighten](references/core/modeling.md) · [Engineering](references/engineering/index.md) · [Domains](references/domains/index.md).
