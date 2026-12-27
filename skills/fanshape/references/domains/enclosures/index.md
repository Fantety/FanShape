# Electronic and electromechanical enclosures

Use for instrument panels, controllers, sensors, hand tools, embedded modules, battery doors and other housings with functional internals. Treat the enclosure as an assembly. The test is whether real parts can be made, installed, located, connected, secured, closed, used and serviced. Do not invent electronics, exact dimensions or performance ratings.

## Choose the next decision

For a new product, work down the table, skipping absent functions. For a local problem, start at that row and check adjoining interfaces. For concept work, give a layout, the alternative it beats, the condition that would reverse the choice and the smallest useful test. For a replica, combine with [reconstruction](../../core/reconstruction.md); distinguish observed features from functional proposals.

| Decision or symptom | Read | Carry forward |
|---|---|---|
| Use, constraints, uncertain CAD, envelopes and layout | [Requirements and layout](layout.md) | Controlling datum, evidence, keep-outs and variants |
| Shell split, seam, fasteners, snap or service door | [Housing architecture](housing.md) | Insertion and closure directions, reactions and release |
| Board supports, edge guides or module carrier | [PCB mounting](pcb-mounting.md) | Seat, locators, reaction to plug force and removal path |
| Plug cannot seat or adjacent cables conflict | [Connectors](connectors.md) | Section through the full mate, plus a [worked fit study](port-study.md) |
| Leads, hoses, harnesses or a tethered lid | [Routing](cable-routing.md) | Populated route in open, moving and closed states |
| FPC, FFC, flat flex or flip latch | [Flexible cables](flexible-cables.md) | Contact orientation, lock access and full-width bend |
| Buttons, switches, knobs or sliders | [Controls](controls.md) | Retention, trigger, stop and return at limits |
| Display, indicator, lens, camera or sensor | [Optical interfaces](optics.md) | Working field through every layer |
| Microphone, speaker or grille | [Acoustic interfaces](acoustics.md) | Separate unobstructed channels and moving surfaces |
| Cell, pack, battery bay or replacement door | [Battery compartments](battery.md) | Protected pack envelope, retention and extraction |
| Heat, ventilation, dust, moisture or wireless operation | [Environmental interfaces](environment.md) | Continuous paths, barriers and test limits |
| Grip, mounting, visual hierarchy and surfaces | [Product form and ergonomics](product-form.md) | Use poses, contact map, silhouette and detail system |
| Print, mold or transition to production | [Process decisions](manufacturing.md) | Per-part process, critical section and proof needed |
| Build order, reopening or revising an existing design | [Assembly, service and change](service.md) | Feasible sequence and regression checks |
| Review or handoff | [Acceptance checklist](validation.md) | Evidence, unresolved risks and only the requested outputs |

Do not skip a necessary interface visible in supplied data just because the user did not name it. A visible flex connector prompts a latch/access check, not a guess at its pinout. If the product is mounted to a moving system, share its frame, permitted service pose and routing limits with the [other domain](../index.md).
