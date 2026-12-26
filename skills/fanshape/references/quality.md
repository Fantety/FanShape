# Verify design intent

For each critical relationship, name the two targets and intended region, coordinate frame, operating state and expected result **before** measuring. Use the actual world instances. A supported panel may rest on standoffs rather than the base; a sensor may need an air gap. Do not infer connectivity from a list of touching parts.

| Intent | Evidence to collect |
|---|---|
| Seated or attached | `interference` or `compare` must show `contact` for a touching pair. Confirm the intended region with geometry, section or interface landmarks, not just any contact. |
| Required gap | Supply `clearance` to `compare`; read each `meets_clearance`, distance and common volume. A gap can be too small. A zero requirement allows separation and does not require contact. |
| Aligned or coaxial | Compare solved world axes, offsets and facing directions with the actual mating features. `assembly` and zero remaining freedom alone prove neither fit nor contact. |
| Cable, tube, handle or link | Check both endpoints against their own targets and directions. For a sweep, `path` on the placed body gives world design frames; check actual solid contacts and nearby obstacles separately. Midspan contact does not prove termination. |
| Access or motion | Specify checked pairs and sample the required travel including intermediate poses with `reach` or `motion`. Do not infer continuous clearance. |

Example using the [fixture](../assets/examples/fixture.iforge) copied to the project. The collar of `pin_b` should sit on `base` at rest and lift away in the trial; `pin_a` should stay seated.

```sh
fanshape inspect fixture.iforge --query '{"kind":"compare","objects":[{"id":"b","part":"base"},{"id":"p","part":"pin_b"},{"id":"a","part":"pin_a"}],"pairs":[["b","p"],["b","a"]]}' --json
fanshape eval fixture.iforge --set lift=6 --save trial.iforge --json
fanshape inspect trial.iforge --query '{"kind":"interference","a":"base","b":"pin_b"}' --json
fanshape inspect trial.iforge --query '{"kind":"interference","a":"base","b":"pin_a"}' --json
```

For coupled inputs, try at least one representative non-default value on a new copy. For specified ranges cover the boundaries and relevant intermediate states. Follow `dependencies`, confirm what moved **and what stayed fixed**, then rerun the affected checks. A successful rebuild alone is not a pass. Return to the intended source, never the trial, for [delivery](delivery.md).

Report **pass**, **violation** or **unverified** per requirement with file, objects, state and evidence. A measured contradiction is a violation. `unchecked`, `uncertain`, null decisions, missing targets/evidence and unresolved locations are not passes. Zero distance alone can hide penetration. Report only pairs and states covered; a clean lint result does not extend that coverage. Correct violations and retest, or explicitly identify outstanding issues.
