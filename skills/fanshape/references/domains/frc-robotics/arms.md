# Arms, four-bars, wrists and grippers

FRCDesign references: 2B, Linkage Intakes, 6328 pivot account, Challenges 2 and 5 and the glossary. Gripper and actuator choices extend these patterns. Define endpoint position, attitude, approach and withdrawal before adding independent axes.

| Mechanism | Connection and decision |
|---|---|
| Single arm | One frame pivot and fixed tool. The endpoint follows an arc and rotates. Reject a good endpoint if the intermediate sweep violates a boundary. |
| Articulated arm | Base → shoulder → upper arm → elbow → forearm → wrist → tool. Define angles relative to each parent. Compare both elbow branches, elbow sweep, reach and stowage. Drive a wrist only if independent orientation is needed. |
| Physical four-bar | Two distinct fixed pivots each carry a side link, both pinned to a common coupler. A parallelogram on the correct branch can maintain orientation; unequal links can change it. Check dead centers, layering and pin parallelism. |
| Virtual four-bar (V4B) | Gears, belt or chain couple downstream and upstream angles without another physical loop. Specify the fixed reference wheel, direction, ratio and initial phase. Relative motion need not be independent. Check tooth skip and slip. |
| Elevator plus wrist or arm | Translate for height, rotate for reach or attitude. Check guide side loads, base, tipping and cable path at elevated extension. |

For a planar pair with parallel axes and common forward zero, lengths `a,b`, shoulder `q1` and relative elbow `q2`, wrist position relative to shoulder is `x = a cos(q1) + b cos(q1+q2)` and `z = a sin(q1) + b sin(q1+q2)`. Subtract oriented tool offset first. Radius between `abs(a-b)` and `a+b` is necessary, not sufficient. Check approach, limits, obstacles and loss of controllability near full stretch or fold.

For a single arm with matching zeros and same-sense parallel axes, keeping world angle `phi` requires `q_wrist = phi - q_arm`. Establish the reference member and verify the [moving-frame transmission](rotation.md). Equal pulleys alone do not establish the law. Include other joints, mounting offsets and handedness.

## Connections and load

- Start a four-bar with four centers, ground length and hole spacings. Drive one independent coordinate on a chosen branch. On duplicated sides check coaxiality, phase, ties, free rotation after tightening and axial clearance to fasteners. Check transmission angle near alignment, not merely solver success.
- Pin a linear actuator at both ends so the line of action can move. Torque depends on the perpendicular distance from pivot to that line. Near zero leverage, large thrust achieves little. Check the whole stroke, bracket shear, side loads and retraction.
- A root motor reduces distal inertia but requires cross-joint transfer. A distal drive adds motor, harness, tool and piece mass to upstream joints. Check reaction paths on reversal and stopping.

## Grasp and handoff

A fixed shelf and moving jaw preserve one datum. Opposed jaws can center if synchronized and tolerant of first contact on one side. Roller jaws require distinct grip and transport drives. A passive cradle must still block escape when inverted.

Draw open entry, closed contact, loaded rotation, release and retreat for small, large, rotated and offset pieces. Support weight geometrically where possible; test friction against wear and acceleration. Compliance should absorb size variation without displacing the exit. Establish receiver control before release, avoid incompatible dual constraints and give the retracting jaw its own escape route. Test empty closure, power loss, off-center grip, snag and retry. See [elevators](elevator.md) and [handoffs](intake.md).
