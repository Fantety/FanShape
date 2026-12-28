---
name: fanshape
description: Design, review, edit and verify parametric mechanical parts and assemblies with FanShape ForgeScript (.iforge). Add, manage and search persistent local CAD parts libraries and reuse components across projects. For mechanisms, enclosures, manufacturing, sketches, reference reconstruction, fit, motion, STEP/STP/BREP, mesh and preview delivery.
---

# FanShape

Use the bundled **local CLI** and keep editable UTF-8 `.iforge` as the authority. Work outside the installation. Never replace a requested original with a redraw. Establish sources, tolerances, assembly, access, operation and withdrawal needs. Mark unknowns unverified. Millimeters, degrees, right-handed Z-up.

## Quick path for fully dimensioned geometry

**Start with the source and query. Do not preload reference pages.** For missing signatures only: `spec --op 'cut,place,place_array'` (optional `--json`). Use the index below for other work.

1. Set `$cli` relative to this Skill: offline `bin/fanshape.exe` (Unix: `bin/fanshape`), catalog `bin/<platform>/` instead. Match manifest, platform and version 0.4.x. Source-only: trusted `FANSHAPE_CLI`. Probe once: `& $cli --version` and `& $cli doctor --no-update-check --json`. Stop on failure. Restricted Windows: invoke directly, no capture, pipe or redirection. Offline `FANSHAPE_NO_UPDATE_CHECK=1`. Report `update_available` versions and release URL once; don't install without approval.
2. Write `model.iforge`, `study.json`, `view.json` directly in a clean project. Keep geometry local and vary **placement**, not construction, for rigid motion. No per-pose scripts needed.

```text
param travel=4
let pitch=20+travel
part pad=box(12,16,6) | hole(d=5,at=[(0,0)])
instance pads=place_array(pad,[(0,0,0),(pitch,0,0)],fixed=true)
```

- `box(w,l,h)`, `cyl(r,h)`, `pipe(ro,ri,h)` centered; `at=(x,y,z)` center **or** `z0` bottom, not both. Keep parts centered in local space. Put world offsets in `place` **once**, not also in `move`. One connected solid per part. `| cut(tool)` / `| add(tool)`, `| rotate(axis=x,angle=90)` about origin then `| move(dx,dy,dz)`. Through cuts may extend past surfaces. `grid(nx,ny,dx,dy)` uses total spans. `sin(a)` / `cos(a)` use degrees. Numeric helper `let f(a)=...`; geometry `template rib(t)=box(t,10,4)`.
- `instance a=place(pad,at=(10,20,0),axis=z,angle=45)` rotates then translates. `mate fix=ground(a)` locks a prescribed pose. Array members are `pads_1`, `pads_2` etc. For a parameter-driven series, keep local parts fixed, derive only placements from inputs. These are discrete snapshots, not a solved linkage. For joint solving, see the index; inspect `coverage` and residuals. No clash does not prove engagement.

Save above as `model.iforge` and this as `study.json` (adapt ids and inputs):

```json
{"kind":"study","cases":[{"id":"low","set":{"travel":2}},{"id":"high","set":{"travel":8}}],"rigid":["*"],"interference":true,"checks":[{"id":"gap","type":"distance_range","a":"pads_1","b":"pads_2","range":[9.99,16.01]}],"measurements":[{"id":"spacing","type":"point_distance","a":"pads_1","b":"pads_2"}]}
```

`view.json`: `{"colors":{"def:pad":[80,120,170],"pads_2":[210,120,60]},"labels":false}`. For a custom camera add `"direction":[1,-2,2]` and **omit** `--view`. Distinguish an input value from a number of frames. When ambiguous, state the interpretation; use the requested pose(s), not a new parameter sweep.

3. Run **one** batch for all requested poses, then render the requested preview. Substitute actual names and values. No separate `eval` or `inspect` per STEP. Each invocation is independent.

```powershell
& $cli inspect model.iforge --query '@study.json' --steps . --receipt checks.json --table motion.csv --issues-only --json
& $cli eval model.iforge --set travel=8 --out preview.png --view iso --size 1024 --preview '@view.json' --no-overwrite --issues-only --json
```

- `--steps DIR` needs an existing directory, new paths and unique portable case ids. Each passing case writes `<id>.step` after actual readback (validity, count, volume, position, size). Implies `--require-pass`: 6 = check failed/incomplete, 5 = output failure. Check warnings, `gate_passed`, `exchange_passed`, paths. For drafts omit `--steps`. Never deliver `--skip-verify` results. For stronger evidence use `--against` with material and interface checks.
- `checks`: `distance_range` measures minimum surface distance, including axis/bore clearances. Use realistic inclusive limits. `measurements`: omit ranges. `point_distance` uses local `pa,pb` (default origins). `projected_displacement` with `"da":[1,0,0]` gives signed B−A along A's X. `signed_angle` uses local `da,db` and `normal` in A coordinates, e.g. `"da":[1,0,0],"db":[1,0,0],"normal":[0,0,1]`. Anchor world readings to a fixed instance with world axes and known origin.
- `rigid:["*"]` compares **all** visible local definitions to the baseline (≤64); use a separate baseline for intentional dimension changes. ≤16 cases, ≤512 total checks + observations. `interference:true` covers all visible pairs (≤256 overlapping bounds per case); inspect contacts. Discrete samples never prove continuous clearance.
- **The receipt is the complete machine evidence.** Read only the short output and `motion.csv` for a passing run. Columns include `set.*`, `measured.*`, `check.*`, and when requested, `solids`, `rigid.required/passed`, `scan.complete/pairs/excluded/candidates/separated/min_candidate_mm`. Blanks are not zeros. The candidate minimum is not a global minimum. No extra summary script or second file check needed. For another run use new CSV, JSON and output paths.

## Other tasks

Before choosing purchased parts use `parts search`; distinguish unavailable libraries from misses. Use `library add` only on request and confirm with `library list`. [Workflow index](references/core/workflows.md): CAD reuse, `--cad-cache`, editing (`--patch`), constraints, functional checks, reconstruction, delivery. [Modeling / lighten](references/core/modeling.md) · [Engineering](references/engineering/index.md) · [Domains](references/domains/index.md).
