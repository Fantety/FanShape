# Climbing: approach, support, transfer and recovery

FRCDesign 1C-4 Telescoping Hook is an assembly exercise; 2D covers stage routing. The suspension, transfer and fault reviews below are engineering extensions, not test results. For FRC robots only, never personnel lifting or human fall protection.

## Draw two free bodies

- **Wheels down:** the chassis supports the robot. Derive approach and hook entry from allowed directions, contact zones, alignment error and sway. Separate tip touch, partial engagement and seating in the load region. Reaching extension is not proof of capture.
- **Suspended:** support moves to the field element. Trace contact → hook → attachment → moving stage → line or positive lock → supports → frame → robot weight. Guides react eccentric moments; do not assume they carry axial weight. Determine swing from mass relative to suspension. Recheck chassis, bumper, other mechanisms and hook opening against the field.
- **Two supports:** examine both seated, one only, sequential loading and unloading one side. For static vertical load `W`, horizontal separation `b` and center projection `x` from the left, ideal `R_right = W x / b`, `R_left = W - R_right`. A negative reaction is infeasible for unilateral support. Do not split impact, acceleration, swing or slack take-up evenly by assumption.

## Read the 1C-4 section

| Area | Arrangement and review |
|---|---|
| Hook | Inner tube and crush block with side spacers. Does loading favor seating? Check prying, anti-rotation, bearing, tear-out and cracks. Spacers do not automatically carry the load. |
| Telescoping guide | Rolling blocks on inner and outer members guide one translation. Check effective separation at extension, eccentric binding, line clearance and pullout stops. |
| Gearbox | Plates clamp the tube with a separate anti-slide connection. Trace slip resistance, local tube pressure and lands left after lightening. |
| Drum | Gearbox output supports one end, outer plate the other. The pull-down line exits tangentially. Check output radial load, alignment, termination, uneven winding, full envelope and reserve. Identify extension separately. |
| Base | Separate moving and fixed groups. Return reactions to chassis nodes or supported ties, not a cover, electrical pan or unsupported sheet. |

## Choose and hold

A telescoping hook trades narrow entry for overlap, routing and pullout constraints. A swinging hook needs a root moment, over-center, swing and opening-direction review. Reusing an elevator requires a new load case: lifting the entire robot changes direction, magnitude and holding needs.

Derive tension from actual supporting spans and directions. Drum torque is approximately the signed sum of tensions times effective radii. Larger radii increase both required torque for a given pull and pickup per turn. Combine redirect tensions vectorially. Verify rope, ends, shaft, mounts and frame independently; mark missing ratings unverified.

Identify what prevents descent when disabled, unpowered, backdriven or without control. For a pawl, brake or pin record location in the drive, blocked direction, engagement evidence, rollback and failure outcome. Electrical braking, reduction, tensioners and software limits are not by themselves proof of holding. Provide independent support and unloading before unlocking.

| Transition | Gate and recovery |
|---|---|
| Align → capture | Show approach and retreat at offset, angle and height limits. Back out of a miss or partial hook without blind tightening. |
| Capture → load | Confirm actual seating separately on each side. Stop transfer on asymmetry; do not force the remaining stroke. |
| Load → hold | Establish suspended attitude, clearance and independent restraint. Do not rely on another command after power or feedback loss. |
| Hold → transfer | Verify the new support is seated and load-capable before unloading the old one. Check swing and accidental unhooking. Never leave both free. |
| Finish → recover | Show reachable external support, unloading and removal even after a jam; responsible personnel must control residual energy. |

Start with unloaded travel, offset capture and interference. Qualified personnel must plan load, restraint and fault tests with rated independent protection, exclusion zones and controlled loads. Keep people out from under suspended loads and away from pinches. Neither CAD, a single lift nor an assumed factor proves safety. Verify season legality separately.
