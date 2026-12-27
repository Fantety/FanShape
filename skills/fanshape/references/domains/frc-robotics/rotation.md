# Rotating connections and cross-pivot drives

Ask **relative to what, and where does torque go?** Fixed means fixed to the immediate parent: a stationary roller shaft can travel with a moving arm. Sources: [1C, 2B, 2C, handbooks, 2910 and 6328](cases.md).

![Fixed groups, rotating interfaces and torque paths for live, dead and through-pivot axles](axes.svg)

| Arrangement | Rigid groups and permitted motion | Torque path |
|---|---|---|
| Live axle | Frame holds bearings; shaft carries driven wheel and working member. Typically inner races turn with shaft and outer races stay with frame. | Drive → wheel → shaft → load. Useful for synchronized coaxial surfaces. |
| Dead axle | Shaft fixed to parent. Roller shell or arm rotates with its driven wheel; usually the outer races rotate, inner races stay fixed. A slow pivot may use bushings. | Drive directly to the rotating member. Stationary shaft carries support reactions, not this drive torque. |
| Through-pivot or zombie axle | Arm turns relative to the through-shaft; shaft turns relative to frame. Two independent groups on fixed support may serve a similar purpose. | Deployment drives arm; roller motor drives coaxial transfer and roller. Keeps motor inboard to reduce moving mass. |

A driven wheel locked to a dead shaft cannot drive its shell. Two outputs locked to one live shaft cannot vary independently. A free guide roller needs no fictional motor. One rigid envelope swinging with the arm checks stowage, not roller spin.

Apply the [five checks per axis](../../engineering/motion.md): support, torque and reaction, axial location, limits and sensing, and service access. In particular, measure deployment angle relative to the arm parent, not the stationary axle or fast roller shaft. Check the [axial stack](transmission.md) after tightening.

## Cross a moving pivot

An onboard motor keeps local centers constant but adds inertia, impact exposure and cable flex. For a frame motor off the pivot check centers, wrap and take-up throughout motion. A coaxial transfer to a parallel arm roller keeps centers fixed but changes the speed reference.

With one positive direction, shaft speed `wp` and arm speed `wa` relative to the frame, a no-slip open belt gives `roller speed relative to arm = (wp - wa) × input pitch diameter / output pitch diameter`. Reverse signs where appropriate; include carrier translation at the contact point. Do not extend this to arbitrary spatial axes.

Test both: lock the arm and turn the shaft; hold the shaft fixed in the frame and swing the arm. The second case may still spin the roller relative to the arm. Holding a piece may require compensation or sequencing. Independent drives can remain kinematically and mechanically coupled.

## Wide arms, wrists and turrets

- Check worst one-sided loading. A synchronization shaft need not be the load pivot. Independent drives need differential feedback and a response to one-sided loss. Compare end angles and loaded mouth diagonals, not just commands.
- Sum signed gravity moments of all downstream groups including the piece. For a horizontal pivot each static contribution is `mass_kg × 9.81 × horizontal_lever_mm / 1000` N·m. Greatest reach may not be worst. Assess acceleration, impact, friction and holding heat separately.
- A vertical turret needs vertical, radial and overturning support beyond steering torque. Offset mass produces overturning, not gravitational yaw drive. Check cable unwind and return for limited rotation. Continuous rotation needs explicit power, signal and piece transfer.

For [ratio and lost-motion checks](../../engineering/motion.md), separate parallel drives from serial stages. Test bidirectional approach and loaded deflection at the actual output, then verify [combined states](integration.md).
