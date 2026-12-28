# Compare the model with the references

For multiple angles of the same exact model, render **one build**, not separate CLI calls:

```powershell
fanshape eval fixture.iforge --out hero.png --out fixture.step --out side.png --view iso,right --issues-only --json
fanshape export fixture.iforge --out full.png --out interior.png --preview '@full.json' --preview '@interior.json' --issues-only --json
```

A single view or preview style applies to all PNGs. Otherwise supply exactly one setting per PNG, in `--out` PNG order, even if a file fails. For custom directions omit `--view` or use `quad` in that slot. A preview file is a complete object, not a patch. Use at most 16 outputs in total. Layout mode supports shared settings only.


For reconstruction, actually look at the images. Render the closest useful match to the principal view and at least one complementary view that exposes depth, the reverse side or a hidden interface. Prefer a side view over a second nearly identical three-quarter view. A missing reference or a host unable to read images means that comparison is **unverified**, not passed. Continue independent measurements where possible.

`direction` points from the scene to the observer. Match the reference landmarks, not a presumed front. Use a separate output per view; for example, with the [fixture](../../assets/examples/fixture.iforge) in your project:

```sh
fanshape export fixture.iforge --out oblique.png --size 768 --preview '{"direction":[1,-2,1],"up":[0,0,1],"center":[0,0,0],"span":110}' --json
fanshape export fixture.iforge --out top.png --size 768 --preview '{"direction":[0,0,1],"up":[0,1,0],"center":[0,0,0],"span":110}' --json
```

- Compare silhouette and proportions first, then offsets and pattern count, openings and insertion directions, occlusion and layers, edge transitions and small identifying features. Inspect the whole before using `hide`, `isolate`, `ghost` or `clip` to expose a suspect region. See `spec --topic views`.
- Separate camera or perspective differences from geometry. Orthographic PNGs cannot calibrate an arbitrary photo. Recheck uncertain dimensions on the solid, not on shaded pixels. Use neutral `colors` when appearance masks a shape difference.
- For each material discrepancy, identify the affected feature or controlling input, [revise a copy](editing.md), repeat the affected measurements and render fresh filenames with the same direction, up, center, span, visibility, colors and pixel size for each repeated view. Reopen the new images. If the evidence cannot resolve a difference, record it instead of inventing a fix.

Use working previews for review, not as additional deliverables unless requested. An unclipped final view and the saved design must describe the same configuration.

## Repeatable display-only cutaway

Copy [fixture.iforge](../../assets/examples/fixture.iforge) and [fixture-cutaway.json](../../assets/studies/fixture-cutaway.json) together. This clips only the plate, keeps the pins intact and hatches the section around the bores.

```powershell
& $cli export fixture.iforge --preview '@fixture-cutaway.json' --out cutaway.png --size 640 --no-overwrite --json
```

`colors`, `offsets`, `hide` or `isolate`, `ghost` and `clip.objects` accept leaf instances, rigid group paths, solved `place_array` roots and definitions (`def:dowel`). Use names inside the export selection. Leaf overrides group/array, then definition, then defaults; offsets are in world mm. Bare definition names also work unless occupied by an instance or group. An array called `row` does not include an unrelated `row_other`. Unknown names fail unless `ignore_unknown:true` explicitly requests warnings; never ignore an empty view. `labels:false` hides view text, `background` is RGB.

Omit `clip.objects` for all layers. The retained side satisfies dot(unit(normal),display point) <= offset. The default is an open cut. For `cap:true` add optional `fill` RGB and `hatch:true`. The cap is computed from display triangles, not an exact section. If contours are open, coincident or ambiguous, move the plane or disable the cap; never present an incomplete mesh as a solid. Use `section` for dimensional evidence. These settings affect only PNG rendering, not materials, exact shapes or exchange files.
