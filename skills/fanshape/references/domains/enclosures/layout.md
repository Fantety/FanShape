# Requirements, component evidence and layout

## Decide what fixes the design

Observe the installed and service poses. Which faces remain accessible when embedded, on a bench, against a wall, worn, held in either hand or mounted to a moving host? Identify view and operating directions, glove use, cable exits, impact exposure, restricted seams, prohibited protrusions, adjacent equipment and what may be removed. Ask for the manufacturing route if it changes the architecture. Separate hard limits, functional needs, process limits and styling preferences.

- **Outside-in:** if the product must enter a slot, clear a host, align to a panel or fit an existing tool, fix that boundary, insertion opening and mounting frame. Reserve wall, fastener, movement and clearance space before allocating the interior.
- **Inside-out:** otherwise fix the working axes, mating planes, grips, display and immovable modules first. Grow the skin from the required volumes, not a uniform offset of a bounding box.
- **Both fixed:** show the section with the least remaining margin. If incompatible, compare turning a component, changing the carrier, splitting a port or moving a negotiable boundary. Do not silently shrink hardware.

## Build a component record

For each critical item record `variant / source / frame / maximum occupied profile / mounting and allowed contact / forbidden zones / working direction / mate and exit / installation and service paths`. Include back-side solder, protruding connectors, latch lids, lens barrels, insulation, adhesive, cushioning, boots, washers and accessories. An absent detail in a STEP model is not proof of absence.

Check measurements against the same revision, axes, units and inclusion of protrusions. A drawing may supply tolerances missing from vendor CAD. Inspect [external solids](../../core/delivery.md) before trusting placement. Photo estimates and family interpolations are not precision locators; parameterize unknowns, request only decision-changing dimensions, and retain the maximum credible local profile. A corrected board length does not rescale hole pitch or connector bodies.

| Model fidelity | Include now | Upgrade when |
|---|---|---|
| Layout | Coarse occupied shape, protrusions, axes and mating locations | A close clearance or insertion route determines the split |
| Installation | Real mounting faces, holes, back-side parts, mates, cables and working zones | A tight corner, fastener or functional surface controls acceptance |
| Critical detail | Verified local vendor geometry, physical attachments and accessories | Require source evidence before claiming final fit; omit irrelevant micro-detail |

## Arrange and challenge

1. Establish one host frame and local component frames. Allocate the [eight envelope types](../../engineering/assembly.md) by state. A plugged-in accessory, driver, release tab and optical field may control more space than the component. Keep check geometry separate from product solids.
2. Place directional elements and externally constrained interfaces first. Next fit large or rigid parts, heat sources and service items, then route flexible connections and detail supports. Reserve structural ties, insulation, fastener access, cover approach and removal before filling spare space.
3. Zone the product by interaction, sensing, power, motion, heat, RF and service. Place a low component below an overhang or a local recess around a protrusion only if the assembled path remains possible. Recheck neighboring pairs, not just each item against the shell.
4. Draw one section through the tightest stack and a second along the hardest insertion. Compare [split strategies](housing.md). If the arrangement depends on temporarily bending a rigid board, crushing a lead or gaining access through a fitted panel, revise the layout.
