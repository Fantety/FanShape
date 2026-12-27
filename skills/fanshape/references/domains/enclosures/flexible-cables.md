# FPC and FFC interfaces

Record width, thickness, pitch, conductor count, length, exposed contact ends, stiffener lengths and thicknesses, same/opposite contact faces, latch style and direction, insertion depths, straight zones and static versus dynamic bend requirements. Equal pin counts do not prove mechanical or electrical compatibility.

1. Give both connector frames an insertion axis and a contact-face normal. Mark the ribbon width axis and face at each end. Trace them around bends; a fold that reverses the contact face is not equivalent to a shorter route.
2. Reserve ZIF flip or slide travel, stiffener grip, straight insertion, full closure, inspection and extraction angle. If the wall blocks access, connect before seating the board and show the connected insertion path, or change the split.
3. Represent width and thickness with an oriented rectangular sweep, segmented arcs, loft or conservative bend volume. Check **both edges**, not only the centerline. Avoid forced twist, folds through stiffeners, a sharp reversal at the connector and using cover pressure to maintain the fold.
4. Measure developed length including insertion and permitted bends, not endpoint distance. Check both extremes with the cover open and closed. Validate actual radius, cyclic life and fold restrictions with the supplier and a physical sample. See [routing](cable-routing.md) for slack and service checks.
