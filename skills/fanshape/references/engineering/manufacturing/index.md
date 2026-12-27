# Select the process before detailing

Identify the intended material, quantity, available process, critical faces, accuracy and finish. If unknown, keep the functional design separate from provisional manufacturing assumptions. Do not infer the production process from a requested file extension.

| Process | Decide first | Release risk |
|---|---|---|
| [FDM / FFF](fdm.md) | Build orientation, support removal, layer loading, deposited paths | Trapped support, weak roots, undersized holes, first-layer interference |
| [Vat resin or powder bed](resin-and-powder.md) | Peel and drainage or powder escape, cleanup and finishing | Inaccessible residue, distortion or loss of small features |
| [Injection molding](injection-molding.md) | Pull direction per part, parting, wall system and critical section | Undercuts, draft consuming fit, shrinkage, sink and ejection damage |
| Other processes | Obtain stock, tool access, minimum feature, setup and tolerance limits | Do not transplant numeric defaults. For machining check internal cutter radii, clamp access and setup datums. For bent stock check bend zones, tool sweep and forming order. |

For a prototype-to-production change, carry forward validated product datums, envelope, mounting faces, user controls and working paths. Revisit wall, joints, ribs, holes, seams, compensation and surface finish; compare both revisions at the same functional sections. Requalify assembly, service and performance. A prototype proves only what was tested on that build.
