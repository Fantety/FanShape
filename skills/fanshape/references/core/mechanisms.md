# Build a mechanism, not a collection of fixed poses

Use this workflow for closed chains, grippers, adjustable jigs, steering, folding mechanisms and synchronized stages. Keep the original design. Resolve the executable as described in [the entry guide](../../SKILL.md); the commands below use that executable as `fanshape`.

## Deliver a series in one run

For a complete small example start with [the two-pad study](#quick-path-for-fully-dimensioned-geometry). In a clean project run `fanshape inspect model.iforge --query '@study.json' --steps . --receipt checks.json --table motion.csv --issues-only --json`. For diagnosis omit `--steps` until ready to publish. The CLI rebuilds each case independently from the one base, measures it, and writes its STEP from that same candidate. It reads the actual bytes back, not a mesh or the base. No change to the saved input. `--steps` implies `--require-pass`. Use new file names and an existing output directory. IDs become `<id>.step` (ASCII letters, digits, hyphen and underscore, case-insensitively unique, no Windows device names). An existing target fails preflight. A failed or incomplete case is withheld; passing cases can still publish. Check `exchange_checks[].published` as well as `verified`. A verified summary is not material equivalence.

`"rigid":["*"]` expands to all visible solids, with the same 64-member and 512-decision budgets. Split studies when necessary; state the combined coverage. `check_count`/`passed` count decisions, `exchange_count`/`exchange_passed` count STEP targets. With a new receipt, the issues view suppresses uneventful cases; `completed_scans` sums pair counts **only for complete interference scans**. A failed scan must still be investigated. `--require-pass` also works with `trial`, `acceptance` and `export` checks. Exit 6 is a negative or incomplete report, not a parser error. Exit 5 means a file failed; inspect the receipt, `failures` and `evidence_failures` and retry only missing outputs in a fresh location. A gate is not a tolerance or a solver constraint.

## Separate design inputs from solved outputs

1. Identify the reference body, rigid members, pivots, interface frames, independent adjustments, locked coordinates and stops. Preserve real source parts and the requested configuration. If a dimension or mating component is missing, label the corresponding check **unverified**. A reduced linkage can test an idea, not certify a supplied assembly.
2. Put independent inputs in `param`, formulas in `let` and local attachment coordinates in the source. Use `place` as a seed and `ground` only for genuinely stationary bodies. Link moving bodies with joints, `mate_point`, `mate_distance` and other mates. A link length is constant; do not recompute it from each desired output pose. Equal endpoint distance alone does not model the link solid, spin, articulation limits or joint clearance.
3. Check `assembly` before adding detail. Read `dof`, `drift_dof`, `redundant`, joint singularities and datum warnings. With `--issues-only`, `reported_instances` and `grounded_instances` count only reported top-level bodies. `all_reported_grounded:true` for a multi-body page signals a fixed snapshot of those bodies. Neither zero DOF nor a feasible solution proves the desired branch. Remove the flag for poses, axes and residuals.
4. Rebuild independent extreme and asymmetric combinations as well as the nominal pose. Check lengths, travel, angles and branch continuity. Use `motion` for joint drives; use `eval --set ... --save ...` for other input combinations. `reach` checks a prescribed rigid trajectory, not a joint solution. Test the relevant solid pairs, tool access, full engagement and removal separately using [design checks](quality.md).

## Worked test bench

Copy [paired-linkage.iforge](../../assets/studies/paired-linkage.iforge), [linkage-pose.json](../../assets/studies/linkage-pose.json) and [linkage-motion.json](../../assets/studies/linkage-motion.json) into the same writable project. Run from there:

```powershell
fanshape eval paired-linkage.iforge --issues-only --json
fanshape inspect paired-linkage.iforge --query '@linkage-pose.json' --issues-only --json
fanshape eval paired-linkage.iforge --set lift_R=30 --set lift_L=-30 --set slide_mm=35 --save offset.iforge --no-overwrite --json
fanshape inspect offset.iforge --query '@linkage-pose.json' --json
fanshape inspect paired-linkage.iforge --query '@linkage-motion.json' --issues-only --json
```

There are nine bodies, just one grounded. In the edited file, expect right/left lifts of +30/-30 mm and a right tie length near 157.013 mm. The original file's sweep checks two pairs at nine positions, not every possible collision. Expect 18 separated pair samples, 27 in-range measurement samples, 18 observations with no acceptance range, and no unchecked measurements. The pointer is prescribed, not a contact simulation. The links are kinematic proxies, not production interfaces or a verified mechanism for any specific product.

## Read the right evidence

- `assembly` (without part or paging) and `motion` accept `measurements`. Each needs a unique `id`, `type`, and `a`/`b` instance or rigid leaf paths. `pa`/`pb` are optional **local** points, defaulting to the respective origins. Use `point_distance` for distance, `projected_displacement` for signed B minus A along local `da` (mm), or `axis_angle` with `da` and `db` only for unsigned directions (0 to 180 degrees). For a signed rotation in a plane, use `signed_angle` with `da`, `db` and a `normal` in A coordinates. The angle from projected A to projected B is right-handed about that normal (-180 to 180 degrees). Check for projection degeneracy (`unresolved`) and wraparound. Directions are nonzero triples. Neither angle reports accumulated turns. Pose output filters do not restrict instruments. Maximum 64 instruments and 2048 samples per query.
- Set inclusive `range:[min,max]` in the reported unit, including the intended tolerance. No range means `measured`, not `pass`. Read `measurement_summary` for extrema and `measurement_counts` for passed, violated, measured and unchecked samples. Failed solves produce no fabricated values. Look at `first_measurement_issue`, `first_issue`, `failed_ranges` and individual frames independently. A static or sampled measurement is evidence, not a solver constraint or an exit-code gate.
- Use `motion.couplings` for a prescribed follower: `target = ratio * direct_source + offset`, in target units (for example degrees per mm with a degree offset). No chains, duplicate targets or zero ratios. Total drives including followers: 16. Include the same relationship in the design for saved poses; queries do not edit source. If the design ratio changes, update the corresponding query too.
- `--issues-only --json` removes pose tables and clear evidence. In `scene` request `interference:true` explicitly. `pair_counts` summarizes actual candidates before paging, not all possible pairs. For `motion`, an unchecked frame is not clear. `check_count` / `passed` refer to tested pairs / separated pairs only. Contact remains visible. `closest_separated` identifies the smallest measured positive separation among these candidates, not a certified global minimum; motion includes the frame index. If absent, never substitute zero. Omit the flag for complete evidence. Sampling never certifies continuous collision freedom.

## Catch detachment and fake travel

Copy [telescoping.iforge](../../assets/studies/telescoping.iforge) and [telescoping-study.json](../../assets/studies/telescoping-study.json) together. Run:

```powershell
fanshape inspect telescoping.iforge --query '@telescoping-study.json' --json
fanshape inspect telescoping.iforge --query '@telescoping-study.json' --receipt evidence.json --table samples.csv --require-pass --issues-only --json
```

The second command deliberately exits **6** and still writes both new files. The CSV keeps failed cases and leaves missing values empty; `set.` columns are inputs, `measured.` columns are observations and `check.` columns are numeric readings behind explicit checks, in mm or degrees as indicated by the JSON. No prior file is replaced. Expect two passes and **two deliberate violations**: a separated rod has negative insertion despite zero penetration; lengthening the stock fails `rigid:rod` despite correct clearance. Use independent `cases` with `id` and nonempty numeric `set`. Keep a fixed local vector from the original member origin to each joint; transform it once by the solved world pose. Do not subtract a moving world point from a reference point. Verify both ends of each member, including off-axis and asymmetric cases. Use `axis_offset` (`pa`, `da` in A for the axis, `pb` in B for the test point) **and** `axis_angle` to check coaxiality. A concentric but withdrawn pin still needs an axial insertion check. Validate the actual bore and pin surfaces; a declared marker is not geometry.

`coverage` describes the entire top-level constraint graph even on a paged assembly. Compare `independently_grounded_instances`, `constraint_components`, `joint_count` and `largest_linked_component` against design intent. In `motion` distinguish membership in drive components from actual changes (`moved_from_saved` over solved samples, up to 32 names in `moved_sample`). A shared base can connect unrelated drives. Neither graph membership nor a small residual proves function.

Use the native CSV for measurements and per-pose coverage. It reports solids, required/passing rigid definitions and requested scan coverage. Blank means no reading; the smallest measured candidate distance is not a global minimum. The complete JSON has `compiled_source_sha256` (compiled text only), actual parameter values and failed rows. Take values and signs from the same run, not a hand-entered chart. A missing observation, failed build or unknown pair is not a pass. When using `--steps`, readback is built in. For separately exported files verify the actual files.

## Avoid repetitive script generation

Use `place_array` for independent copies of one definition. For one connected part with different positions, angles or sizes, use a restricted solid template and explicit rows:

```text
template rib(x,h,a)=box(8,4,h) | rotate(axis=z,angle=a) | move(x,0,0)
let stations=[(0,10,0),(5,14,8),(10,12,-5)]
part bracket=fuse_rows(rib,stations)
```

A template has 1 to 12 positional numeric arguments (scalars, pairs or triples). It expands to registered geometry, not an arbitrary program. Use pure `let` functions only for math. No nested templates, recursion, external files, solved-pose feedback or assembly declarations inside a template. `fuse_rows` expands 1 to 64 explicit argument lists to ordered additions. Every step must yield a valid connected solid. Check a failing one-based row and its source line; never drop it silently. Inspect the declaration with `kind=source`, its inputs with `kind=dependencies`, and rebuild with changed parameters.

External analysis can still be appropriate for load models, optimization or reports. Do not let a script become the only editable source, silently redraw requested parts, bake every body into a ground constraint, or claim an external estimate is an exact CAD check.

## Quick path for fully dimensioned geometry

**Start with the source and query. Do not preload reference pages.** For missing signatures only: `spec --op 'cut,place,place_array'` (optional `--json`). Use the index below for other work.

1. Locate the CLI as described in [the entry guide](../../SKILL.md).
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
