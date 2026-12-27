# Motors, reductions, belts, chains and axial stacks

FRCDesign: 1B, 1C flipped gearbox, reversal, vertical rollers and centering, 2B, 2C, Motion Components and Designing for Controllability. First decide [which member receives torque](rotation.md). These are layout calculations in mm and degrees, not sizing guarantees.

## Work back from the output

1. Specify working speed, sustained and peak loads, acceleration, reversals, holding and power-off state. Use effective roller radius, empty and full drum radii, or arm gravity moment through travel. Speed and torque must come from one achievable operating point, not free speed combined with stall torque.
2. Check supply, current limiting, efficiency, duty and heat. [Distribute reduction across stages](../../engineering/motion.md). Fit the largest driven and smallest driving members before intermediate axes and plates. Allow ratio or belt changes without dismantling the robot.
3. Record each driver, driven member, rigid coaxial group, direction, support, plane offset and adjustment freedom. Two freely rotating wheels on the same intermediate shaft do not compound. For combined motors trace each path to the same output speed and direction; check loss of one drive and backdriving.

| Drive | Initial geometry | Check before fixing axes |
|---|---|---|
| Standard unshifted external spur gears | Pitch diameter `d = m z`, `m = 25.4 / DP` for inch diametral pitch. Centers `(d1+d2)/2`. Each external mesh reverses. | Match module/DP, pressure angle, face overlap and materials. Clear tooth tips. Do not set centers from outside diameters or slide a mesh apart for tensioning. |
| Bevel gears or rack | Use paired mounting angles, pitch cones and mounting distances. A straight rack travels ideally `πd` per revolution along the pitch line. | Check axial thrust, actual direction, independent rack guides and engagement at both ends of a sector. |
| Timing belt | For pitch `p` and `z` teeth, pitch diameter `p z / π`. Pitch length equals belt teeth times `p`. Sum tangent spans and wrap arcs, choose a stocked length and solve centers again. | Verify profile as well as pitch, width, flanges, minimum pulley, wrap, installation and idler back-bend. Open runs turn together. Do not transfer inline chain adjusters to belts. |
| Roller chain | Links are chords: pitch diameter `p / sin(180° / z)`. Choose series, rows, link count, connector and take-up. | Allow outer span beyond pitch circles. Keep sprockets coplanar and shafts parallel. An adjustment segment on oscillating chain must never enter a sprocket; do not use a non-wrapping segment on a circulating loop. |

Equal external gears give opposite, equal speeds for paired rollers. Adding an ordinary idler reverses the end relationship again without changing magnitude. For serial belts account for each stage's preload on bearings and accumulated drag. Transport backlash may be unacceptable at an aiming joint.

## Package the gearbox

- **Single stage:** locate the motor flange and carry case reaction into the plate. Overlap gear faces, straddle the output load with supports, and set plate spacing with standoffs. Fit pilots, shaft extensions, flanges, screw ends and tools together.
- **Two stages or mixed gear/belt:** stagger planes to clear large and small wheels, belt edges and ties. Fix rigid mesh centers first. Adjust belt or chain independently, moving a whole box if needed. Recheck other stages, clamping lands and wiring.
- **Flipped box (1C-5):** an output facing opposite the motor describes packaging, not rotation. Check removal from both ends, clamp coverage across slots and edge distance at limits. Prevent tube collapse and sliding.
- **Planetary and external shafts:** verify actual stage order, adapter and permissible radial and thrust loads. If the output already supports one end, avoid adding redundant rigid bearings without accommodation. Provide independent motor and gearbox extraction.

## Read three separate chains in axial section

1. **Stationary:** frame → plates and ties → seats → outer races on a typical live axle. A flange retains in only one direction. Identify the opposite stop, shoulder or cover. A retainer on a flexible side plate must clear the inner race.
2. **Rotating:** end restraint → inner race and required spacer → drive and working member → spacer and inner race → opposite restraint. Identify co-rotating faces and intentional float. Use hex, spline, key or verified clamp; a round sliding fit does not transmit positive torque. Compare bushings for slow heavy motion, needle bearings with suitable races for radial space, and actual ratings for combined loads.
3. **Retention:** allocate end screws and washers, collars and tools, ring groove access and shaft shoulders. Recheck strength after turning down an end. For a dead axle locate the fixed shaft to the frame and rotating body to the shaft independently. A light tube-end nut is not automatically suitable for a load-bearing joint.

For facing stops `B` and captured length `S` in one chain, calculate `B_min - S_max` and `B_max - S_min`. Negative free play can bind; excess float misaligns. Treat preload separately. After tightening test drag, rubbing, tracking under load, reversal and temperature. Do not confuse plate standoffs, shaft spacers and crush blocks. See [tolerance chains](../../engineering/tolerances.md).
