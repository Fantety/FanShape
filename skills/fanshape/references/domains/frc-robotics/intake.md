# Intake, indexing and controlled handoff

Contact is not acquisition. For rollers, wheels, belts, grippers and diverters, count success at downstream control. Sources: [1C, 2C and intake examples](cases.md).

| Layout | Use when | First rejection test |
|---|---|---|
| Fixed through-frame or low opening | Continuous passage in permitted attitudes; no deployment needed | Season boundary, ground scrape when pitched and structural path around cutout |
| Single-pivot slapdown | One arc connects stowage and pickup over bumper | Closest intermediate approach, floor angle, height and frontal impact path |
| Four-bar | Entry position and orientation cannot follow a single arc | Dead center, branch reversal, link collision and left/right phase. Not all four-bars preserve orientation. |
| Flip before transfer | Pickup and onboard entry differ in height or direction | Retention throughout rotation, premature release, return with a missed piece |

In 2C the front travels over the bumper while the final roller stays inboard. This reduces moving length and stowed height but changes handoff gap with arm angle. State the permitted transfer window and when retraction is inhibited instead of requiring feed at every angle.

![Shared control region and contact velocities of opposed rollers](flow.svg)

## Derive surfaces from the piece path

1. **Elevation:** place outlines at first bite, lift-off, highest obstacle, reversal and takeover. Draw contact velocity and opposing constraint at each point. If the first contact ejects, change position or direction before increasing speed.
2. **Plan:** trace side extremes and skew entry. A wide mouth captures; centering can occur later. Inclined rollers need forward and inward components. If opposing guides stall forward motion, stagger the throat or stage drives. A ring hole or long diagonal can miss the central wheels.
3. **Along the route:** identify active surfaces, reactions, freedoms and escape at each section. On one piece datum and path let `s_in` be first reliable downstream drive and `s_out` last reliable upstream drive. Positive `s_out - s_in` gives overlap but still needs compatible speeds. Zero leaves no margin. For a negative gap explain support, inertia or gravity and test the slowest entry. CAD estimates contact zones, not traction.

## Compression and speed are separate variables

Along the grip direction, required total deformation `delta = local undeformed thickness t - free gap g`. Opposed parallel rollers give `g = centers - R1 - R2` at the throat; a plane gives axis distance minus radius. Recompute for curves, staggered wheels and hollow pieces. Check `t_min - g_max` for lost bite and `t_max - g_min` for excessive demand. This is not per-side compression, force or permission for rigid penetration. Compare a stiffer surface for a soft piece with compliant wheels or suspension for a hard one. If extremes conflict, consider floating support, staged contact or pre-alignment. See the [gap study](gap-study.md).

Surface speed magnitude `v = π D n / 60000` in m/s for effective diameter in mm and loaded rpm. The roughly twice-maximum-drive-speed floor roller heuristic attributed to 254 in 2C is only a first trial for that pickup, not a transfer, clamp or launch rule. Compare projected contact speed to approach speed in the same frame, including arm motion, obliquity, droop and slip. Under dual grip match forward velocities or release upstream before deliberately spacing pieces. Compare surface speeds, not rpm. Tune grip and guidance before gap and speed, one factor at a time.

## Connect the working surfaces

- In 2C frame pivots support the arms. A reduction and equal-ratio belt drive a cross-shaft; chains at both ends drive wheels fixed to the arms. A different power path crosses the pivot to the rollers. Do not merge these shafts. Main plates mount to the frame and outboard supports reduce end deflection. Trace impact through arms, stops and joints.
- Space compliant live-axle wheels for guides, or use a full roller for continuous width. A dead-axle shell turns on end supports and receives torque through a shell-fixed end, not the stationary axle. Check segmented seams against narrow contact bands.
- Equal external gears can reverse one shaft before belts distribute drive. Support vertical rollers at both ends, stagger drive planes, and check cumulative drag, true contact velocities, branch signs and axial layers in mixed transmissions.
- For pneumatics check both limits and loss of pressure. For spring assistance check stored energy, rebound and disabled holding. A shared motor needs an explicit sequencing mechanism and a way to keep rollers turning at the end of deployment; do not assume independent control.

## Who may release the piece?

An indexer locates, separates or queues; a feeder hands off when downstream is ready. If they share a drive, resolve any conflict between continued intake and delayed release.

| Transition | Required observation | Failure response |
|---|---|---|
| Capture → control | Receiver takes control before upstream withdraws | Persistent entry and no downstream detection: stop stacking; distinguish slip, jam and blind spot. |
| Control → stage | Repeatable park off high-speed surfaces; separate following pieces if permitted | A blocked sensor may represent different pieces. Use edge history, position or another observation. |
| Stage → release | Path free, aim and speeds stable, permitted count | Confirm exit before refilling; re-establish occupancy after power loss. |
| Reverse → recover | Verify exit and upstream room before coordinated reversal or release | One-way features and steps may block return. Provide safe disabled clearing access. |

Place sensing to distinguish first touch from takeover. Test empty, offset, partial, adjacent pieces and moving structure; a ring hole can produce multiple edges.

## Prototype diagnosis

- Fast approaches push pieces away: film first contact and log loaded speed to separate height, speed and slip.
- Edge entries turn sideways: compare first-contact timing, transverse velocity, funnel length and snagging on holes or corners.
- High current over the bumper: slow each stage independently and inspect tight sections, reaction surface and dual grip before adding drive.
- Drops only on retraction: step through stationary arm angles, then vary timing to separate window loss from [through-pivot coupling](rotation.md).

Group trials by approach, offset, speed and piece condition. Record attempts, successful transfers, time, peak current, jam location and reversibility. Continue to [shooter](shooter.md) if applicable.
