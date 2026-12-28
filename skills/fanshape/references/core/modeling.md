# Modeling and assemblies

Keep dimensions, names and comments meaningful. Parameterize the controlling feature first. Use `fanshape spec --topic profiles` or `--topic sketches` for exact signatures; check `requires exactly one of` before combining alternatives. Use semantic selectors such as `edges(from=mounts)` rather than transient IDs. For openings crossing the outer boundary use `cut`.

## Diagnose a machining member

`face=top` selects the highest supporting plane of the **current** solid, not the local surface below the requested point. A raised boss can put that plane above another land. For a localized failure, read `error.argument.machining`: one-based `member`, `face`, workplane `uv`, definition-local `entry`, outward `normal` and, for a bore, `diameter` in mm. Compare any entry coverage in the reason with the cutter area. No member is guessed for a failed compound boolean. Check placement, existing openings, recess, floor and operation order before changing the operation.

If a deliberate opening needs an explicit cutter, keep the specified **diameter**: `hole(d=9)` corresponds to `cyl(d=9,h=...)`, not `cyl(9,...)` (radius 9). Set axis, start and end explicitly, reconstruct counterbores or countersinks if required, and recheck the bore, wall and depth using `features`, `faces` or `section`. A successful cut alone does not verify intent.

For repeated solids with varying dimensions, or links between moving bodies, see [templates and mechanisms](mechanisms.md).

## Plate lightening

Use `lighten` on one constant-thickness plate with perpendicular sides and line or circular boundaries. Cut through holes and slots first. Leave counterbores, blind pockets and edge finishing for later. Use `fanshape spec --topic features` for workplane axes: coordinates are not relative to the translated part center.

- `lighten(wall=4,tool_r=2,hole_wall=5,ribs=path([(-40,0),(40,0)]),rib_width=4)` reserves the outer rim, inner loops and a connecting rib. `tool_r` is a radius. `hole_wall` defaults to `wall`. Pair one XY line/arc path or a list of paths with the full `rib_width`.
- Reserve seats or clamp pads with `keep=keepout(circle(5),at=grid(2,2,64,34))` or a list of keepouts. Include all required clearance in the profile. Ribs and keepouts preserve existing material only. Check that they reach the intended areas.
- The default cuts through from `face=top`. Connect isolated pads to the frame with ribs or use a blind cut such as `depth=4` on a 6 mm plate. Narrow corridors can disappear or split. If no tool fits, review the tool and margins rather than silently reducing a requirement.

Copy the [cross-braced plate](../../assets/examples/lighten-plate.iforge) to a writable directory and run:

```sh
fanshape eval lighten-plate.iforge --set rib=8 --save wider.iforge --no-overwrite --json
fanshape inspect wider.iforge --part plate --query '{"kind":"lighten"}' --json
```

Read `lighten[0].pocket_count` (4) and `reduction_percent` (about 51.52%, down from 55.23% with 6 mm ribs). `count` counts operations. The same reports appear under `validation.plate.lighten` in build and lint results. Each percentage uses the volume just before that operation; do not add them. This is design history, not STEP feature recognition. Check final interfaces and load paths separately; volume savings do not prove strength or machinability.

## Function-driven geometry

Prefer exact primitives when possible. Otherwise use a pure `let f(t)=...` or `let f(u,v)=...` with scalar inputs, captured numeric parameters and a scalar, XY or XYZ result. Trig uses degrees. Pass the function name, not an array of samples:

- `profile(foot,t=(0,360))` makes an XY profile, closing with a line if necessary.
- `path(wind,t=(0,720))` makes a sweep spine or guide. `closed=true` needs position and tangent agreement. Use the reported `twist` total to correct a residual frame rotation.
- `surface(wall,u=(0,360),v=(0,1))` must enclose one solid. Use `cap=true` only for planar openings, or `thickness=1` to offset an open surface along the oriented normal (negative reverses it).

Try the [spring and fluted post](../../assets/examples/function-spring.iforge) with `eval function-spring.iforge --set pitch=7 --save revised.iforge --json`. Check `validation.coil.fits` and `validation.post.fits`. Optional `tol=0.01` mm targets sampled spline position error, not a continuous bound. Run `inspect revised.iforge --query '{"kind":"path","name":"route","min_radius":5}' --json`. For spline segments, an unresolved radius is not a pass. If a fit fails, check parameter ranges, degeneracy and frequency before changing tolerance. Discard rejected candidates; export and independently recheck the saved file.

## Frames and references

Sketches, sections and joint endpoints use local coordinates. `place.frame` is a world pose or a local-to-world mapping. `datum_relative` uses base axes; `datum_align(local,target)` sets an initial pose, not a joint. Distinguish `space=part,owner=pin`, `space=instance,owner=mounted` and `space=world`. Relabeling a frame never transforms it. Resolve `datum_warnings`.

Run `fanshape inspect FILE --query '<object>' --json` with these objects on the [mounted pin](../../assets/examples/relative_datums.iforge):

- `{"kind":"datums","name":"pin_tip","instance":"mounted"}`: read `world_frame`, not the local `frame`.
- `{"kind":"sketch","name":"pin_base","instance":"mounted"}`: read `solved_world` and require `projection.status=solved_pose_times_local`.
- `{"kind":"dependencies","name":"pin_tip","direction":"both"}`: check owners, inputs and consumers.

On the [housing](../../assets/examples/bound_interfaces.iforge), use `{"kind":"interfaces","definition":"housing","mode":"compact","type":"cylinder","axis":"z"}`. Follow `next_offset`. Filtering does not narrow `resolution.count`. Require one stable local match before reusing `forge_script`. For example, `datum_axis(housing,faces(axis=z,radius=bore_d/2),u=x)` binds by design intent. Recheck after a diameter change. Never bind a transient world face or choose the first ambiguous candidate.

## Assemblies and clearance

For repeated parts or rigid modules use `instance tiles=place_array(tile,positions=grid(100,100,990,990),fixed=true)` as in the [10,000-instance example](../../assets/examples/large-assembly.iforge). Grid distances are centered spans, not pitch. Members `tiles_1_1`, `tiles_2_1` etc. are independent bodies; use a member in a mate and `--selection tiles` for the set. `linear(n,step)`, `radial(n,r,angle=0)` and XY/XYZ lists number members from `_1`. Optional `frame` transforms offsets; `fixed` defaults to false. Shrinking an array must not leave dangling references.

Use `eval large-assembly.iforge --summary --profile --json` for `part_count`, `profile.unique_geometry` and build costs. Omit `--summary` for per-part validation. `scene`, `assembly` and `bom` support `offset` and `limit`; follow `next_offset`. BOM quantities cover this page of occurrences only. For a local exact collision check use `inspect large-assembly.iforge --query '{"kind":"scene","bounds":[[-496,-496,-2],[-494,-494,2]],"interference":true,"limit":4}' --json`. Candidate pairs cover the entire filtered selection, not just the page. Inspect the pair evidence, not just the candidate count.

When previewing a cached layout use `--summary` to omit object tables. With explicit `preview.center` and `preview.span`, layout can load finer cached meshes for a close-up; check `profile.fine_meshes_loaded`. A layout is never verified geometry.

`doctor --json` reports the worker budget (default 16384 MiB, 1800000 ms per request). An explicit `--budget policy.json` such as `{"memory_mb":8192,"timeout_ms":600000}` overrides the corresponding environment settings. For `E_BUDGET` review `error.usage` when present and narrow the work or adjust the budget. Never assume an unlimited machine.

Once a design contains an instance, all parts are definitions. Inspect solved instance names for world checks. On the [fixture](../../assets/examples/fixture.iforge), build with `eval fixture.iforge --set lift=6 --save lifted.iforge --json`. Inspect the new file with `{"kind":"assembly"}`. Check `pin_b` moved by 6 mm and `pin_a` did not. Check degrees of freedom, joint limits and drift; a deliberate free spin is not necessarily a defect.

Use `{"kind":"interference","a":"base","b":"pin_b"}` for one pose. Zero distance alone cannot distinguish contact from penetration. For motion give explicit `pairs`, examine `first_issue`, `failed_ranges` and unresolved samples. Use `reach` for prescribed rigid travel or `path` for sweep checks. Samples do not prove continuous clearance or change the saved pose. Rebuild the intended pose for delivery.
