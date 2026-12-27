# FDM / FFF design and release

Select an orientation **per printed part**. Trade bed contact and warping against visible surfaces, hole accuracy, stair steps, tensile loads across layers and access for cleanup. A convenient print pose can weaken a snap root or distort a locating face. Check the slicer with the intended material, nozzle, actual line width, layer height, perimeter count, top/bottom layers, gap fill and infill. Nozzle diameter is not extrusion width.

## Provisional layout ranges

These examples from the enclosure design notes are **starting hypotheses for ordinary desktop prints in mm**, not capabilities, universal defaults or load ratings. Prefer measured coupons in the same orientation, material, engagement length and settings. Keep separate [fit parameters](../tolerances.md).

| Feature | Initial range and convention |
|---|---|
| Small unloaded shell / general electronics shell / frequently handled shell | Wall 1.6–2.4 / 2.0–3.0 / 2.4–3.5 |
| Divider / rib | Thickness 1.2–2.0 / 1.2–2.4 |
| Board edge / uncertain module / connector body | Per side 0.5–1.0 / 0.8–1.5 / 0.5–1.0, plus actual handling space |
| Internal noncontact feature | Gap 0.5–1.5 |
| Simple button guide or nonprecision lip | Per side 0.2–0.4; test for binding, wobble and finish |
| Plain locating hole / tube insertion | Diametral difference 0.3–0.6 / 0.4–0.8 |

Do not apply free-fit ranges to press fits, precision slides, snaps, seals or threads. Size wire channels from populated bundles and insertion access.

## Change the geometry before relying on support

- Inspect unsupported ceilings, long bridges, hidden ledges, curved tunnels and islands. Compare reorientation, a split, sloped gusset, or roofed/teardrop horizontal hole where the mating profile permits. A 45° slope is a trial, not a machine limit. Show how trapped supports leave without damaging a datum.
- Compare chamfers with large downward fillets near the bed. Account for first-layer flare at lips, guide steps, slots, bores and seam faces. Check flatness after cooling.
- For repeated service consider captive nuts or inserts. Provide actual bore allowance, dense surrounding perimeter paths and tool room; sparse infill is not an insert seat. Verify layer direction, heat, creep and pullout on a sample.
- [Inspect each export](../../core/delivery.md) separately from the solid: units, size, intended components, boundaries, manifold edges, degeneracy, winding, stray fragments, fine holes and slots. Check self-intersections separately if not established. In the slicer verify bed contact, paths on thin walls, bridges and removable supports. Without a slice or coupon say so.
