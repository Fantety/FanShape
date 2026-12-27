# Compare the model with the references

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
