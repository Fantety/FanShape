# Verify design intent

For each critical relationship, name the two targets and intended region, coordinate frame, operating state and expected result **before** measuring. Use the actual world instances. A supported panel may rest on standoffs rather than the base; a sensor may need an air gap. Do not infer connectivity from a list of touching parts.

| Intent | Evidence to collect |
|---|---|
| Seated or attached | `interference` or `compare` must show `contact` for a touching pair. Confirm the intended region with geometry, section or interface landmarks, not just any contact. |
| Required gap | Supply `clearance` to `compare`; read each `meets_clearance`, distance and common volume. A gap can be too small. A zero requirement allows separation and does not require contact. |
| Aligned or coaxial | Compare solved world axes, offsets and facing directions with the actual mating features. `assembly` and zero remaining freedom alone prove neither fit nor contact. |
| Cable, tube, handle or link | Check both endpoints against their own targets and directions. For a sweep, `path` on the placed body gives world design frames; check actual solid contacts and nearby obstacles separately. Midspan contact does not prove termination. |
| Access or motion | Specify checked pairs and sample the required travel including intermediate poses with `reach` or `motion`. Do not infer continuous clearance. |

Example using the [fixture](../../assets/examples/fixture.iforge) copied to the project. The collar of `pin_b` should sit on `base` at rest and lift away in the trial; `pin_a` should stay seated.

```sh
fanshape inspect fixture.iforge --query '{"kind":"compare","objects":[{"id":"b","part":"base"},{"id":"p","part":"pin_b"},{"id":"a","part":"pin_a"}],"pairs":[["b","p"],["b","a"]]}' --json
fanshape inspect fixture.iforge --query '{"kind":"trial","candidates":[{"id":"rest","set":{"lift":0}},{"id":"bad","set":{"diameter":0}},{"id":"lifted","set":{"lift":6}}],"checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json
fanshape eval fixture.iforge --set lift=6 --save trial.iforge --no-overwrite --json
fanshape inspect trial.iforge --query '{"kind":"interference","a":"base","b":"pin_b"}' --json
fanshape inspect trial.iforge --query '{"kind":"interference","a":"base","b":"pin_a"}' --json
fanshape inspect trial.iforge --query '{"kind":"acceptance","checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json
```

Use `trial` **before saving** to test 1–16 independent parameter sets against the same checks. Each starts from the named input file, not the previous candidate. Give each a distinct nonempty `id` (up to 128 bytes, no control characters) and a nonempty numeric `set`. Across the batch allow up to 512 checks and 256 pair measurements. No candidate writes a file. In this example `rest` violates the gap, `bad` fails to build and `lifted` passes. Read each `candidates[].status`, not just the exit code: review `error` for `build_failed` and `results` for any violation or unresolved check. `geometry.samples` shows at most eight differing solid summaries, not proof that other shapes are identical. Apply the chosen values separately with `eval --set` to a new file, then recheck it. If the input changed, rerun the trial first.

Use `acceptance` for one-shot checks on visible solid names at one pose. The lifted trial above must pass both checks; the original seated `pin_b` would violate the trial gap. Use distinct ids, up to 128 checks and 64 unordered pairs. `minimum` is in mm; zero allows separation, unlike `contact`. Inspect each `results` item and `evidence`; only overall `status=pass` passes. A violation can coexist with unresolved checks. Rerun explicitly; requirements are not stored in the design.

For coupled inputs, try at least one representative non-default value on a new copy. For specified ranges cover the boundaries and relevant intermediate states. Follow `dependencies`, confirm what moved **and what stayed fixed**, then rerun the affected checks. A successful rebuild alone is not a pass. Return to the intended source, never the trial, for [delivery](delivery.md).

Report **pass**, **violation** or **unverified** per requirement with file, objects, state and evidence. A measured contradiction is a violation. `unchecked`, `uncertain`, null decisions, missing targets/evidence and unresolved locations are not passes. Zero distance alone can hide penetration. Report only pairs and states covered; a clean lint result does not extend that coverage. Correct violations and retest, or explicitly identify outstanding issues.

## Check the load and its space

`contact_chain` in acceptance, trial or study is shorthand for adjacent `contact` checks only. `{"id":"train","type":"contact_chain","parts":["input","sleeve","hub"]}` produces `train:1` and `train:2`; repeat the first name at the end only for a closing contact. Use `distance_range` for intended running fits. IDs must be distinct **after** expansion. Contact at any face is not proof of a specific seat or coupling.

In a static `acceptance` query, `keepouts` may accompany or replace `checks`. Reserve room for a missing part, a rotating envelope, a service tool, an insertion path or a flow passage. For example:

```json
{"kind":"acceptance","keepouts":[{"id":"opening","center":[25,0,40],"shape":{"box":[14,25,18]},"minimum":0.5},{"id":"stock","center":[0,0,100],"shape":{"cylinder":{"axis":"x","radius":12,"height":90}},"minimum":2}]}
```

These are temporary exact B-Reps centered in **world** mm, against all visible solids including those hidden in previews or outside an export selection. Box sizes are full XYZ spans; cylinder axis is x/y/z. They never enter the assembly or STEP. Zero permits contact, not penetration. Only use the portion that must remain free, away from intentional seats. Update fixed centers and dimensions after edits. Inspect candidate pairs and bounds exclusions. At most eight gauges within 128 total requirements; their candidate pairs share the 64-pair budget. This tests a specified volume, not a continuous trajectory. Use reach for sampled motion.

`eval model.iforge --checks '@interfaces.json' --require-pass --out model.step --receipt full.json --issues-only --json` checks this exact edited build before delivery, independent of exported subset. If any requirement is violated, unresolved or unchecked, expect `gate_passed:false`, `delivery_blocked:true`, exit 6, and no new design outputs, saves, cache or bundle. The receipt is still written. Rerun from the original input with the edits. Without `--require-pass`, non-passing measurements are diagnostic. Errors and independent exchange verification still apply. `--fit` never gates publication. See the [working module](modeling.md#design-a-working-module).

## Functional acceptance studies

Copy the [stepped gauge](../../assets/studies/engagement.iforge), [travel](../../assets/studies/engagement-reach.json), [endpoint candidates](../../assets/studies/engagement-trial.json), [service lanes](../../assets/studies/service.iforge) and [withdrawal samples](../../assets/studies/service-reach.json) together into a writable directory. These are explicit demonstration gauges, not sourced mating hardware.

```powershell
& $cli inspect engagement.iforge --query '@engagement-trial.json' --issues-only --json
& $cli inspect engagement.iforge --query '@engagement-reach.json' --json
& $cli eval engagement.iforge --set opening=12 --save relieved.iforge --no-overwrite --json
& $cli inspect relieved.iforge --query '@engagement-reach.json' --json
& $cli inspect service.iforge --query '@service-reach.json' --json
& $cli eval service.iforge --set height=8 --save lifted.iforge --no-overwrite --json
& $cli inspect lifted.iforge --query '@service-reach.json' --json
```

The 4 mm tip enters a 6 mm opening but the 10 mm shoulder cannot follow. At 5 mm travel the static gap passes but the tip does not seat; at 10 mm the tip seats but the shoulder hits the panel. Require both contact at the intended stop and 0.4 mm panel clearance, then check travel from zero. At 12 mm opening both endpoint checks pass. Confirm the intended contact region separately with `section` or landmarks; contact alone is not a depth measurement.

Both service lanes are clear at their start and finish. The intermediate brace blocks both the driver and cartridge. Raising it by 8 mm clears these samples. Check withdrawal as well as insertion, and verify any tool rotation or changing order separately. `reach` does not check pairs within the moving set. A measured violation is a failure; missing or uncertain evidence is unresolved. Even with no sampled issues `continuous_verified` is false.

For an unexpected sweep, compare `path.endpoints` (the `endpoints` field of a path report) and the full solid's projections in each endpoint frame with world-axis bounds. The section can extend beyond the centerline along world axes. These projections are not isolated end faces. Read `validation.<instance>.warning_sources` for the definition, operation, line, one-based postorder feature index and kernel text. Inherited events are not re-attributed to downstream features. Test suspected tangencies and narrow overlaps with operand sections, not diagnostic guesses.

## Functional limits and independent cases

For `acceptance`, `trial` and `study`, `distance_range` bounds the minimum solid gap in mm, not a specific interface. Require no penetration; a separated gap within length tolerance of a boundary is unresolved. For instance-local anchors put a [mechanism instrument](mechanisms.md) in `checks` with an inclusive `range`. Missing frames are unresolved. Do not count an unbounded observation as a check.

`study` accepts 1..16 independent `cases`, `checks`, `rigid` (up to 64 visible leaf names), `interference:true` and optional unranged `measurements` (up to 64). Request at least one requirement. Limit: 128 requirements per case, 512 requirements plus observations overall, 64 distinct check pairs and 256 surface pair measurements across cases. A full scan needs 2..128 visible solids and at most 256 overlapping bounds per case; it allows contact and excludes provably disjoint bounds. `rigid` checks identical resolved local construction and datum bindings or pinned leaf identity, not just volume; choose fixed-length parts, not intentionally varying designs. `status:pass` is limited to requested tests. `complete:true` may include violations. `--issues-only` omits successful readings, not their evaluation. Never infer continuous clearance.
