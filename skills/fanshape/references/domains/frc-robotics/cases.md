# Selecting FRCDesign examples and interpreting evidence

Use course codes, categories, teams and seasons to identify references on FRCDesign.org. Lessons explain reasoning; write-ups report motivation and tradeoffs. CAD index entries are selected from titles and descriptions, not evidence of internal construction, measured performance or legality. The comparisons below are engineering questions. No network access or external model is required.

| Decision | Compare | Question to resolve |
|---|---|---|
| Why different deployment for rings? | Pivoting Intakes: 1678, 1778, 6423 (2024) | Does slapdown, cross-pivot drive or flip solve entry, mass or handoff height? What holds the piece if interrupted? |
| Wide capture and centering | Pivoting: 2910 (IR @ Home); Linkage: 4089, 1678, 6800 (2022) | Separate guide direction from deployment trajectory before comparing drives. |
| Shared deployment and roller drive | 3847 (2022, spring assisted) vs 1778 (2024, through-pivot) | Shared power is not a shared axis. Can rollers run with arm parked, retract loaded and reverse independently? |
| Add or remove spin? | Shooters: 1678 (2022), 6328 (2024 independent zones), 2910 (IR @ Home compact backrollers) | Identify object, spin axis and desired target contact before speed differential and stored energy. |
| Aiming freedoms | 2A fixed; 2910 multi-use hood and 6800 hood/turret (2022) | What coverage justifies extra handoffs, locks, wiring and mode changes? |
| Pivot stiffness and backlash | Pivots: 2910, 6328 (2023); 1690 lantern gear sector, 5460 belt-driven double joint | Compare output direction error, support and service, not transmission labels. |
| Low entry and electronics | Swerve Drivebases: 2910 (2023), 1678, 6328, 972 (2024) | Compare drop centers, through openings and inverted pans for lost clearance, structural paths and access. |
| Straight extension | Continuous: 1678, 3847 (2023); Cascade: WCP GreyT and two-/three-stage examples | Compare actual relative travel and media. The two starred cascade examples were explicitly unbuilt and untested. |

## Four design accounts

- **1678 · Rapid React Shooter (2022):** integrated indexing and launch, backrollers to manage backspin, adjustable hood for angle. Compare bounce-out and repeated-shot droop. Re-establish desired spin with a new piece rather than copying ratios.
- **2910 · Dead Axle Pivot (2023):** triangular support for fixed pivot, transverse drive shaft linking sides and a pivoting adjustment for final chain centers. Shaft shoulders, opposed bearing flanges and both plates locate the reduction. Recheck shoulders and plate spacing together. Separate load pivot, synchronization and tensioning; verify phase and other centers after adjustment.
- **6328 · A-Frame Pivot (2023):** earlier joints had reversal loss, compliance and difficult service. The redesign used removable joints, stationary support and a lower drive. Inner clamps could shift to grip the fixed shaft, with external rings at the second joint for axial backup. Metal plates carried bearings; formed tube inserts located and spaced the sides. Cross braces were riveted on permanent sides and bolted on removable ones. Reduced compliance was a goal, not a quantified result. Test bidirectional approach, loaded deflection and replacement repeatability.
- **2910 · Charged Up Drivebase (2023):** ties and pan preserve frame relationships with electrical mounts and routing. Before opening a route or changing superstructure, recheck both structural and wiring paths.

## Lesson map

| FRCDesign section | Look for | Local guide |
|---|---|---|
| Layout Sketch Best Practices | Frame, boundaries, field, piece paths and states before outlines | [Integration](integration.md) |
| 1A, three exercise groups | Tubes, ties, rectangular and triangular structures, gussets, motor mounts, rivets and frame | [Construction](construction.md) |
| 1B, fundamentals and exercises | Axles, supports, speed/torque, single and compound gear, belt and chain drives | [Transmission](transmission.md) |
| 1C-1,2,3,6,7,8 | Planar intake, live/dead rollers, launch, reversal, vertical rollers and centering | [Handoff](intake.md) |
| 1C-4,5 | Telescoping hook and flipped twin-motor box | [Climber](climber.md), [gearbox](transmission.md) |
| 1D, 1E | Shared frame, pan and upper mounts, electrical, battery and removable bumpers | [Chassis](chassis.md) |
| 2A Basic Shooter | Rigidity, exit speed, compression, wrap, spin, efficiency and layout | [Shooter](shooter.md) |
| 2B Dead Axle Pivot | Strength, friction, power, tension and backlash | [Pivot](rotation.md) |
| 2C Slapdown Intake | Pickup, impact, pivot, rollers, zombie axles, layout and assembly | [Intake](intake.md), [drive](rotation.md) |
| 2D Cascade Elevator | Guides, drive chain, reeving, clamps, ends and assembly | [Elevator](elevator.md) |
| Motion Components and Designing for Controllability | Support, retention, play, tension, limits and feedback | [Rotation](rotation.md) |

## Transfer limits

- From 1D to 1E, verify corner and pan support before packaging. Compare 3005 (2023) motor placement and 5460 (2023) rail lightening without importing mounting faces from another model.
- Compare 1C-4 with 2910's 2022 hood reuse. A telescoping hook needs guides, lifting and holding. For shared hardware draw separate shooting and suspension free bodies, including locks, reverse loads and mutually exclusive modes. Reuse does not qualify any hood for lifting.
- 2D drives the first stage then couples via rope. Both 1678 and 3847 (2023) use continuous systems: external rope and open-top carriage versus external timing belt with constant-force springs. Counterbalance is not locking; recheck bends, width and stored energy when changing media.
- Challenges 1–5 cover chassis, gearbox and articulated arm, ball launch, intake and integrated manipulation. V4B in the glossary is a transmission-coupled [virtual four-bar](arms.md). Challenge constraints are not game rules. Best Practices and Resources distinguish layout, assemblies, parameters, fixed connections and vendor models. External belt, chain, shaft, spacer, lightening and hole tools do not imply local operations.
- 2A uses an Infinite Recharge foam ball; 2C demonstrates obstacle pickup with a different piece. Recalculate passage, compression, speed and contact zones for rings, tubes or asymmetric shapes.
- In 2C → Pivot → Gear Ratio, two 4:1 stages, unity transfer and 12 driving 48 imply `4 × 4 × 1 × (48 / 12) = 64`, conflicting with the stated `42:1`. This flags a textual inconsistency, not the actual build. Trace the real train before selecting a ratio. Neither value is a default.
