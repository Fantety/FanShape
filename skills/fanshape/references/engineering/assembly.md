# Assembly, operation and service

**Fit at rest is only one state.** Work from the most constrained insertion, working direction or load. State which part is held, what moves relative to it, and which contacts are seats, intentional compliance or forbidden contact. Assign a local frame to each interface; use a common world frame to check the installed system.

## Reserve space by state

| Envelope | Include | Test that exposes a bad layout |
|---|---|---|
| Occupied solid | Actual outline, fasteners, protrusions, insulation, pads | Section the nearest feature, not just the bounding box. |
| Manufacturing variation | Extremes of size, location, angle, warp and finish | Move the largest part toward the smallest opening. |
| Installation | Approach, temporary tilt, grip, alignment and release | Can the last part pass everything already installed? |
| Connected | Mating body, boot, exits, bend, coupled accessory | Can it reach its seat without relying on deformation? |
| Operation | Finger, glove, key, tool shaft, handle swing, latch | Repeat with neighbors populated and the product mounted. |
| Motion | Travel, stops, return, dependent motion, slack | Test the closest intermediate pose, not only the endpoints. |
| Functional | Sight, sound, light, sensing, antenna and flow paths | Check openings and obstructions through the whole stack. |
| Service | Unlock, disconnect, withdraw, replace, re-zero | Can the first release be reached while everything is still in place? |

Only model envelopes that can affect a decision. Use conservative proxies to reject layouts, then refine close calls with real profiles. Keep gauges and alternative poses in separate studies, not in manufacturing output. A collision with a bounding box is a reason to refine, not necessarily a collision with the real part.

## Plan and test a sequence

1. Write the assembly order as `already present → operation and direction → temporary support → seat or retention → next accessible interface`. If A must be installed before B and B before A, change the split, fastening direction or removable carrier.
2. Trace reaction paths for weight, insertion force, torque, extraction and upset conditions. Locate first, support loads, then clamp. Check [fastening](fasteners.md) and [fit limits](tolerances.md) after tightening, not just loose alignment.
3. Try both assembly and removal. A latch may engage from outside but require access from inside. A tether may need an intermediate service pose. Decide what can remain attached and how to prevent a loose part from falling into a blind cavity.
4. For motion, sample approach, capture, maximum displacement, reversal and withdrawal. Include alternative orders for independent axes, critical changes of direction and failure recovery. Check a permitted stop contact separately from forbidden intrusion elsewhere.

In FanShape, distinguish definition, instance and world frames. Follow [assembly queries](../core/modeling.md) and [verification](../core/quality.md): `interference` for a pair, `compare` for quantitative gaps, `reach` for prescribed rigid travel, `motion` for solved joints, `path` for routed geometry. Record pairs and intervals. Sampled rigid motion does not prove continuous clearance, elastic deformation, tool usability or strength. Mark those limits and specify the next check.
