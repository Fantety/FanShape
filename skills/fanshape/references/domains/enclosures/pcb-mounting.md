# Boards, carriers and populated modules

Set the mounting plane from actual allowed contact patches, not the tallest component. Record board thickness range, outline, hole pattern, edge connector offsets, front/back component heights and protruding joints. Do not infer mounting holes from a photo. Trace external plug, switch and cable forces into support near the load, not through a solder joint or an unsupported span.

| Approach | Benefit | Failure to check |
|---|---|---|
| Standoffs and screws | Positive seat, repeat service | Head, boss, washer, tool or tip strikes pads, traces, solder or parts |
| Short edge ribs, corners and end stops | Little area, no holes | Corner is populated; wrong orientation fits; rigid stops duplicate locators |
| Slide rails | Easy guided assembly | Connector cannot pass the rail, tapered slot pinches or blocks withdrawal |
| Cover capture, pads or snaps | Fewer loose parts | Thickness extremes let the board rattle or force it to bend on closure |
| Adhesive or separate carrier | No holes or modular preassembly | Bond area, layer thickness, cure, release path or additional fasteners are missing |

A typical separation of duties: ledges set height, side ribs locate across the board, an end stop sets length, a lid lip or screws retain, and chamfers guide entry. For two locating holes consider one round locator and a second relieved along the pitch direction; allow other mounts to float. Compare with [joint principles](../../engineering/fasteners.md). Do not constrain every edge, hole and connector tightly at once.

**Verification:** inspect board-to-seat contact at intended regions; check underside, test points, exposed pads and neighboring boards against supports, lid and hardware. Sweep the populated board through the entrance without bending. Try reversed orientation, loose and tight stack limits, [plug insertion](connectors.md), latch access and removal grip. If a connector is the position anchor, derive its aperture from the same frame and recheck the far edge with tolerance. Preserve unrelated mount coordinates after a board revision.
