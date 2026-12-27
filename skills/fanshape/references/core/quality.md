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
