# Reconstruct an object from references

Start from the requested use, not the number of parts. A clearance envelope, a mating part and a visual replica of the same object have different acceptance tests. For measuring supplied CAD rather than interpreting an image, see [external parts](delivery.md).

## Read the evidence before drawing

1. Identify the version and state in each view (open/closed, installed/detached). Establish a shared origin, axes, handedness and scale from a reliable dimension. Cross-check a second length and an asymmetric landmark before transferring positions. A pitch is not the full span. Do not transfer a pixel scale between planes, crops or perspective views.
2. Inventory the silhouette, cutouts, functional regions, repeat counts, seams and visible layers. Trace what mounts, enters, moves, supports or must stay clear. Read labels, mounting patterns and openings together: an actuator and a socket can share a footprint; a flange bolt pattern does not establish the direction of flow. Check the other views for occlusion, not just presence.
3. Keep a short working record for each critical fact: **specified/measured** (source, frame, units), **derived** (relationship), **estimated** (basis and plausible range), or **unknown**. Keep estimates adjustable with `param`; use `let` for derivations. Ask only if missing or conflicting evidence blocks a critical interface or function. Otherwise state the assumption or omit unsupported geometry. Do not mirror a hidden side by default.

## Choose fidelity

| Target | What to represent |
|---|---|
| LOD 0 | Maximum occupied envelope only. |
| LOD 1 | Basic shape, mounting datums and interface positions. |
| LOD 2 | True primary contours, major structures and functional features. |
| LOD 3 | Also reproduce supported visible transitions, local features, connections and appearance regions. Default for an unqualified physical replica. |
| LOD 4 | Internal parts, manufacturing features, tolerances and actual relationships only where supported by engineering data. Not certification. |

Explicit simplification or fit-only instructions override this default. These are delivery targets, not commands or validity levels. Never grade by body count, source length or polish. Preserve the requested functions at every level; if an envelope cannot answer a fit question, say so.

## Build in passes

Locate the controlling faces, axes, pattern and access directions first. Derive dependent locations from these anchors, including both ends of a routed part. Check sizes and orientation before adding subordinate geometry. Then add the features that explain the reference: recesses, shoulders, lips, feet, repeated hardware, transitions. Use preview colors for supported appearance regions; do not cut the model merely to tint it. See [modeling](modeling.md) for coordinate spaces and selection.

Complete a [visual comparison](visual-review.md) and [check the critical relationships](quality.md). Report the achieved scope, relevant measurements, assumptions, simplifications and remaining unknowns, not an unsupported fidelity claim. No separate report file is required.
