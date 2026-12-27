# Driven motion, support and feedback

Use for a rotating joint, driven roller, hinge, wheel, translation stage or coupled actuator regardless of product family. Write one line per moving group:

`parent → moving member · allowed motion and range · driver · load path · independent stop · measured variable · power-off state`

Fix only intended freedoms. For a passive hinge there may be no drive. For a carriage, separate side-load guidance from axial actuation. For a coaxial drive, separate bearing support, torque coupling and retention. When the parent moves, express rates and displacements in that parent frame before comparing outputs. Two parallel actuators may require synchronization rather than a second independent degree of freedom.

## Five checks per axis

1. **Support:** trace impact, gravity, grip reaction and drive tension separately from working member through bearings and parent to fixed support. For long or fast shafts start with two separated stations near or straddling the load. Check overhang bending and how any third support accommodates misalignment. Select for load, speed and friction.
2. **Drive and reaction:** follow rotor to load and case to structure. Label every crossing as rigid coupling, transmission or free support. Bearings, contact and concentricity alone cannot deliver positive torque. Check reversal and stall.
3. **Axial location:** identify stops in both directions for shaft, rotating body and transmission plane. Clamp only members meant to move together. At float limits avoid rubbing, disengagement and mistracking.
4. **Limits and sensing:** distinguish normal travel, deceleration, hard stops and zero. Return stop loads to structure, not wires, sensors or jams. Measure the output relative to its parent, not a fixed shaft or fast transfer shaft. For motor-side inference account for lost motion, elasticity, slip and position recovery after shutdown.
5. **Service:** simulate unloading, detensioning, lateral withdrawal, reassembly and homing. Two supports may trap a shaft. Check neighbors, tools and wires; recheck alignment, phasing, drag and end play.

## Ratios and lost motion

Use `i = input speed / output speed`. Multiply driven/driver tooth ratios in series, not across parallel branches. Ideal speed is input divided by `i`; estimate torque from input times `i` and overall efficiency. Record direction separately, especially after mirroring. For short reversing stages compare direct mesh; for long runs compare compliance, preload, adjustment travel and service. Check neighboring stages after moving a tensioning base; example center corrections are not defaults.

Approach one target from both directions unloaded to expose backlash or binding. Then approach from one side and load/unload to isolate flex. Small-angle tip error is approximately `arm length × angular error in degrees × π / 180`. Budget error before changing stages, alignment, tension or output sensing.

## Evidence through travel

Distinguish hard limits, nominal positions and transitions between operating modes. Test intermediate interference, release and reversal, one axis leading, the other leading and interrupted recovery. A failing state may be unreachable by design: document the constraint or interlock that actually excludes it. If two axes share a derived parameter, test that relationship after changing each independent input.

In [FanShape assemblies](../core/modeling.md), inspect solved joint frames and remaining freedoms. Use named pairs for motion and [measure margins](../core/quality.md) at critical poses. A simplified rigid moving group may answer packaging questions without proving internal spin, force, stiffness, backlash or control timing.
