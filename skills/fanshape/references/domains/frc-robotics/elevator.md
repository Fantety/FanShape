# Elevators, slides and telescoping stages

FRCDesign 2D, 1C-4 and [continuous and cascade cases](cases.md). Distinguish guidance, traction, travel stops and power-off support. The same reasoning applies to horizontal extension and traveling wrists, without assuming gravity return.

## Work back from usable travel

1. In elevation mark the fully extended work point and stowed pose. Separate base `B`, first moving stage `S` and carriage `C`. Deduct guides, overlap, stops, attachment and routing zones from each rail. Tube length is not stroke. Draw ties and rails in front view; section the usable width of each layer.
2. Attach each guide to one stage and run it on a continuous neighboring track. Separate contacts laterally and longitudinally to resist shift, twist and pitch while permitting translation. Find the last effective supports at full extension. For moment `M` resisted by a couple spaced `b`, force scales as `M/b` in consistent units. Short overlap can sharply increase reactions.
3. Tie uprights into chassis nodes against overturning. Crossmembers set width, resist twist and may take rope reactions. Use plugs to clear tracks and crush protection for through-clamps. Keep seams, hardware, gussets, harnesses and holes off running faces. Recalculate offsets and rope planes after changing guide style.
4. Check one-sided racking, shaft synchronization or independent feedback, squareness, parallelism, preload and left/right height. Do not pull a jammed side straight with the other. Establish insertion order for ties, guides and nested stages.

## Classify by routing, not appearance

| | Cascade | Continuous |
|---|---|---|
| Link | Drive the first stage. Fixed-length runs over moving redirects couple later stages. | Trace one continuous drive path across stages, attachments and stops. |
| Motion | The equal-travel 2D example moves relative stages together. | Friction, moving mass and stops can change sequence. Inner-first is not guaranteed. |
| Tradeoff | Predictable relation, but several stages rise early. Check center of mass, line width and first-stage force. | May keep more structure low. Check transition impact, return order and alternative intermediate states. |
| Passage | Outboard runs can free the center; check unequal reactions and moving spans. | Same endpoint height can hide different obstructions by intermediate stages. |

![Cascade lift routing, relative travel and world displacement](lift.svg)

**Derive the ratio.** With up positive, anchor on B, run over an upper pulley on S and down to C. Assume vertical taut spans, both ends below the pulley and constant wrap. World heights give `L = (zS - zB) + (zS - zC) + constant`. At fixed length, `ΔzC = 2ΔzS`. Relative travel S/B and C/S is 1:1. A 100 mm first-stage rise gives 100 mm carriage rise relative to S and 200 mm in world coordinates. Ignoring stage mass and losses, work balance gives twice the endpoint load at the first stage. This only explains lifting: define a down-run or verified return force.

## Trace the 2D assembly

- **Drive:** the base supports reduction and sprocket; a clamp or comb couples the straight chain run to S. Keep clamp travel within that run, clear of sprockets and tubes. Preserve motor removal.
- **Anchor:** the crossmember takes clamp reaction. A separate base plate with an independent rope clamp differs from fastening both plates into the crossmember. Avoid loosening structure to adjust rope. Check crushing and cutting at edges.
- **Redirect:** label owner stage, endpoints, plane, wrap and retention at each pulley. Inspect crossings in 3D, side rub, return slack, derailment and crossmember intrusion.
- **Ends:** label pullout restraint, adjustment and tools. 2D uses a fixed end and ratcheting tension adjustment. Uneven adjustment can change phase. Require independent support, unloading and the appropriate procedure before balancing; recheck left/right references. A tensioner is not a fall arrest.
- **Limits:** separate homing, operating limits and structural stops. Identify the stage actually sensed. A motor or first-stage measurement need not locate a slack carriage. Never let a termination, guide or harness become the stop.

Check ratings, minimum bend, termination efficiency, wear, brake holding and power loss independently. Provide reliable external support for service.

## Alternative drives and acceptance

For drums, belts or chain, map fixed and moving ends, redirects and signed take-up, including bare and full drum radii. A single pull cannot push back. For bidirectional systems check both lengths against slack and binding. For racks, screws or actuators guide side loads independently. Separate screw rotation, nut anti-rotation, thrust and radial supports; use actual lead and do not assume self-locking. For a pivoted actuator inspect pin distances and vanishing leverage.

Model one prismatic joint per adjacent pair. Share an input only for a proved relation. Enumerate feasible sequences for continuous stages. Check retracted, breakaway, both sides of transitions, offset mid-stroke, minimum overlap, reversal, homing, one slack side, sensor loss, shutdown and service. One interpolation is not all states. For robot weight see [climber](climber.md).
