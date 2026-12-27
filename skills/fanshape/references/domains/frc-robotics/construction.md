# Structural joints: describe the connection

FRCDesign sources: Structure, Materials, Fasteners, 3D Printing and 1A, 1C, 1D, 2C, 2D. Choose the joint from its free body and assembly order, not from a universal bolt count or hole diameter. Use [shared joint selection](../../engineering/fasteners.md) for bolts, shoulders, inserts, taps, rivets, bearing faces, grip and locking.

| Interface | Build the connection | Likely failure and check |
|---|---|---|
| Rectangular frame or box | Butt rails and crossmembers; gusset both members. Close another plane where needed and tie sides together. | A rectangle can rack into a diamond. A single-plane brace may leave torsion free. |
| Triangle, diagonal or tie | Terminate close to nodes; lock adjustable ties and check square. | Tension-only links slacken on reversal, slender compression members buckle, off-node joints bend rails. |
| Tube end to tube or plate | Use accessible L/T gussets or fix a plug inside the tube first when a guide must pass flush. Connect through the adjoining member. | Check actual cavity, radii, insertion and pattern. An end plug does not prevent crushing the neighboring tube. |
| Through-clamped thin tube | Plate → near wall → crush sleeve/block → far wall → washer and lock. | Short spacers allow collapse; long ones prevent seating. Provide insertion and recovery mid-tube. An external spreader is not internal support. |
| Gearbox or paired plates | Place rigid standoffs or ties near load. Calculate shaft spacers separately. | A rotating shaft is not a cross tie. Check plate gap, shaft parallelism, wheel planes and drag after tightening. |
| Removable module | Establish seating, lateral and anti-rotation datums before clamping. Use captive nut strips in blind rows. | Fit trapped strips and plugs before closing. No unrecoverable loose hardware on removal. |
| Motor or tensioning slide | Establish shaft and mesh plane, then mounting face. Span slots with clamping area; add positive reaction stops as needed. | Clear tools and motor withdrawal. Adjustment must not remove other supports or slip under reversal. |

## Material and mass decisions

- Define hole groups, supports, occupied volumes and mating faces before contour and pockets. Maintain lever arms on both legs of a gusset. Wiring holes, tool windows and large blends can sever a stressed net section.
- Compare aluminum tube and plate for frames, machined blocks for compact multi-face joints, steel at wear or concentrated loads. Polycarbonate can flex as a guide or form a supported impact panel; impact resistance is not stiffness. Spread clamp pressure and check chemical compatibility. Review SRPP direction and clamping, wood backing under applicable rules, and actual composite layup and joint data before assuming capacity.
- Keep continuous ribs connecting seats, mounts, stops and corners. Allow cutter radii and local relief at square inserts without erasing clamp faces. Compare deflection, fixturing and cost before and after [plate lightening](../../core/modeling.md#plate-lightening), not just volume.
- Evaluate printed spacers, integrated blocks, guides, pulleys and sensor mounts using [FDM constraints](../../engineering/manufacturing/fdm.md). Check delamination, bore accuracy, heat, creep and impact. Metal torque inserts still need anti-rotation and pullout restraint. A compliant guard cannot establish a rigid aiming datum. A course example is not load qualification.

Section the thickest stack, rehearse installation and replacement, then verify load, bending, twist, vibration loosening and actual manufacturing errors separately. See [axial stacks](transmission.md).
