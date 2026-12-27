# FRC shooter: work backward from the scoring window

For FRC game pieces only. Diagnose inconsistent entry, inconsistent release and post-release contact with the robot or target separately. Sources: [2A, 1678 and other examples](cases.md).

## Layout

1. Draw the scoring window, obstacles, robot and full piece outline for near, far and representative lateral offsets. Establish allowable release position, height, direction and tolerances. Try fixed geometry with chassis alignment first. Add pitch, an adjustable hood or yaw only for coverage or timing.
2. Locate the **last constrained point**, not the wheel center. Trace the complete outline along the expected exit tangent. Check hood end tangent, changing gap and recontact. A tangent or drawn arc shows initial direction and obstruction, not an actual trajectory.
3. Work back through release, effective contact, first bite, feed and staging. For a bend or S-turn identify who takes over at each curvature reversal. A feeder still gripping the trailing edge can determine speed and attitude together with the wheels.
4. Connect exit, aiming datum, feedback and load-bearing structure. Check side spread, twist and shift relative to that datum during acceleration, reversal and passage, not only unloaded parallelism.

| Pattern | Benefit | Tradeoff |
|---|---|---|
| Flywheel and passive hood | Compact acceleration arc | Passive friction changes energy and spin. Longer contact can add drag or delay release. |
| Flywheel and active backrollers | Differential surface speeds control ball spin | Mechanical coupling fixes ratio. Independent drives need separate readiness checks. Recheck entry and drive as hood moves. |
| Opposed or independently driven zones | Symmetric drive or tailored spin for rings | Top/bottom and left/right differences act on different axes. Check contact bands, staggered bite and one-sided slip. |
| Pitch assembly or turret | Less dependence on chassis heading | Feed interface can move away. Recheck balance, wiring, reactions, limits and exit clipping. |

1678 used backrollers in 2022 to manage excess ball backspin and bounce-out; 6328 used independent zones in 2024 to add ring spin. Transfer the decision process, not the direction of the change.

## Support and adjustment

- In 2A a chassis crossmember locates both plates; a front tie controls vibration and separate standoffs set passage width. Return drive reactions to the plates. Keep pulleys near supports, derive centers from a common datum and seat spacers only against co-rotating races. Support the curved backing from ties rather than letting a flexible guide set plate width. Test sight-to-exit angle during operation.
- For an adjustable hood separate guidance and drive. The 1678 account uses an arc gear and pinion. Check center, guide radius, mesh trajectory, end support, independent locking and stops. Do not jam teeth as a stop.
- Contact width is not rotational inertia. Check speed ratings, retention, balance, radial growth and guarding. Do not assume a compliant pickup wheel is rated for this use. Keep independent zones off a common locked shaft.

## Separate the variables

- **Rotation vs feed:** draw [contact velocity arrows](flow.svg) along the same exit direction. Opposing wheels can spin oppositely yet both propel forward. For an ideal rigid ball with two diametrically opposite no-slip contacts in a straight passage, signed speeds `u1,u2` give center speed `(u1+u2)/2` and spin magnitude `abs(u1-u2)/(2R)` in rad/s for m/s and radius in m. Only a trend check; not for slip, deformation, curved channels, multiple contacts or rings.
- **Compression vs wrap:** map [free gap and deformation demand](intake.md) separately from contact start and end. More arc is not guaranteed time or efficiency. Distinguish late bite from slip, and excess compression from drag or a resisting feeder. Recheck all after a hood change.
- **Wheel vs exit speed:** compare effective diameters at loaded rpm and calibrate against measured exits. Equal diameter need not mean equal inertia. More inertia may reduce droop for the same extracted energy but slow initial spin-up. Recovery also depends on available power and load.
- **Angle vs repeatability:** verify guidance and drive separately. Check transfer at pitch endpoints and intermediate poses and combined yaw/pitch. See [rotation](rotation.md).

## From first piece to cadence

Stage clear of fast surfaces. Release only with known piece location, stable aim, all drives ready and a free path. Use measured recovery and repositioning, not a universal delay. If loading is possible at one angle only, budget return, confirmation, aiming and release.

| Symptom | Discriminating test and record |
|---|---|
| First good, then short | Compare isolated shots with planned cadence. Record spin-up, minimum rpm, recovery and release timestamps. |
| Correct mean, wide spread | Hold angle and speed; vary entry offset and wear separately. Record first bite, left/right departure and direction distribution. |
| Bias after aiming | Approach the same angle from both sides with fixed feed. Measure actual output, datum movement and cable pull. |
| Entry followed by bounce-out | Separate incidence, spin and contact location. Count both entry and final retention. |

Use an appropriately rated and guarded prototype for baseline tests. Vary one of feed, gap, contact zone, differential or angle at a time. Record condition, attempts, errors and failures; repeat with different pieces. Without data, give candidates and pending tests, not range, success or reliability guarantees.
