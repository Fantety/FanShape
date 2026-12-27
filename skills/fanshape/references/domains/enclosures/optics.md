# Cameras, sensors, displays and light paths

Distinguish barrel size, mechanical mounting clearance and optical clear aperture. An 8 mm barrel in an 8.5 mm bore has 0.25 mm centered radial clearance; this says nothing about vignetting.

- Locate the optical reference plane and axis from component data. Include focus travel, mounting tilt, board location error, wall section, trim, lens protector, adhesive, glass and host obstructions. A hole centered on a package may not align to the active area.
- For an initial symmetric cone at distance `L` in front of the reference plane, test `R >= R0 + L tan(full_field_angle/2) + offset_allowance`. Use the effective clear radius `R0` at that plane. Check each restrictive section and extreme pose; use actual rays or a pyramid for rectangular fields, including horizontal, vertical and corner limits. This approximation is not lens data.
- Compare an outward flare, recessed seat, light baffle, protective ring or independent glass ledge. Keep loads off the lens and glass, and avoid parting marks in the optical region. For emitter/receiver pairs such as ToF sensors, isolate paths and test internal reflections and crosstalk with the actual cover.
- For displays and indicators check the active area and viewing angles through the bezel, alignment, light leaks, touch access, flex exit and hand obstruction. For nonoptical sensors substitute the specified working volume and environmental access. CAD can show occlusion, not image quality, calibration or sensing reliability.
