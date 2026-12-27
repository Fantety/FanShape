# Chassis, bumpers and electrical packaging

References: FRCDesign 1A frame, 1D swerve, 1E complete chassis and [Swerve Drivebases](cases.md). These are layout decisions, not season inspection dimensions.

## Start at the ground contacts

1. Establish forward, ground, tire contacts and steering centers. Track, wheelbase, frame perimeter, bumper profile and rule measurement boundary are distinct. Derive rail height from the selected module's actual ground-to-mount geometry.
2. In elevation inspect loaded ground clearance, low crossmembers and protruding bolts. In plan sweep steering through a full turn. Separate frame-fixed housing, steering group and spinning wheel according to the actual module. Do not rotate a fixed motor with the entire module.
3. Place corners, intake mouth, lift roots, climbing reactions and battery extraction before crossmembers. Trace `floor → wheel → module mount → rails and crossmembers → superstructure` and impact in reverse. If the module closes a frame corner, plan how to hold square during removal.
4. Build the support polygon from actual contacts. With known masses compare the weighted center-of-mass projection to each tipping edge stowed, extended, asymmetrically loaded and carrying a piece. This does not prove stability under braking, obstacles or impacts. Once suspended, use [climbing supports](climber.md).

| Layout | Connections and tradeoff |
|---|---|
| Closed perimeter | End joints, gussets or module mounts connect rails; crossmembers carry reactions from both sides. Check both diagonals, coplanarity, module removal and passage. |
| Drop center | Carry bending through transitions to the outer frame, not a cantilevered thin plate. Check obstacles, bottom hardware and wiring. |
| Through-frame opening | Redirect loads with side rails, rear tie, upper bridge or effective shear panel. Reassess torsion and loaded mouth spread after removing a rail. |
| Bellypan or upper brainpan | Attach at structural nodes. Decide whether it carries shear or just electronics. Preserve load paths around cutouts; check raised mass, access below and debris. |

For corner/side, inverted or handed modules verify seats, patterns, bolt and nut directions, driver path, axle end, steering zero and tire change. Mirrored mount datums do not imply mirrored motors, connectors, cooling or encoder access. Relieve pan corners before locating attachments. Reserve through-bolts in top gussets before riveting.

For differential or fixed wheels lay out drive planes, axle supports, tire deflection, end retention and tension adjustment. A dropped center wheel changes which contacts support the robot. Check side scrub as well as free rotation; confirm roller orientation and corner handedness on omni or mecanum arrangements.

## Removable bumpers

Separate energy-absorbing cover, rigid backing, frame support, attachment and positive retention. Transfer impacts through the backing, not soft locating material. Each segment must resist outward, upward and longitudinal escape. Review corners, joints and both ends of large openings.

In the 1E example backing studs enter slotted frame brackets. Nuts clamp the backing; a retaining recess blocks upward escape when tight. Show entry, locked retention and lift-out after loosening. An open slot alone is not a lock. Try replacements with the intake and lift stowed, including spare/color changes. Check applicable material, coverage, support, height and attachment rules separately.

## Electrical interfaces and pit service

| Group | Reserve and test |
|---|---|
| Battery | Place low with balance and specified orientation. Support below, constrain sliding and retain against lift or overturning with a separate strap or latch. Protect strap edges and unload cables. Show release, disconnection, extraction and relock with mechanisms safely parked. |
| Controllers, distribution and main disconnect | Rigidly secure, avoid conductive contact, reserve terminals, lugs, cooling, bends and tools. Keep labels, terminals and shutdown control accessible without major disassembly. |
| Radio, indicators, IMU and vision | Check vendor and season constraints. Preserve repeatable orientation, visibility and field of view with piece, stowed and extended. Test vibration and remounting; keep guards outside the sight cone. |
| Harnesses and pneumatics | Relieve both sides of moving interfaces. Protect penetrations and avoid belts, tires and pinches. Check shortest, longest and reverse strokes for bunching, tension and windup. A plug is not a stop. See [routing](../enclosures/cable-routing.md). |

Keep strap slots, support bands and mounting islands tied to the main ribs during lightening. Test real frame twist, free modules, bumper and battery swaps, and upper-interface alignment. See [construction](construction.md).
