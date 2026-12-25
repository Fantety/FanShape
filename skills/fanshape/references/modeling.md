# Modeling and assemblies

Keep dimensions, names and comments meaningful. Parameterize the controlling feature first. Use `fanshape spec --topic profiles` or `--topic sketches` for exact signatures; check `requires exactly one of` before combining alternatives. Use semantic selectors such as `edges(from=mounts)` rather than transient IDs. For openings crossing the outer boundary use `cut`.

## Frames and references

Sketches, sections and joint endpoints use local coordinates. `place.frame` is a world pose or a local-to-world mapping. `datum_relative` uses base axes; `datum_align(local,target)` sets an initial pose, not a joint. Distinguish `space=part,owner=pin`, `space=instance,owner=mounted` and `space=world`. Relabeling a frame never transforms it. Resolve `datum_warnings`.

Run `fanshape inspect FILE --query '<object>' --json` with these objects on the [mounted pin](../assets/examples/relative_datums.iforge):

- `{"kind":"datums","name":"pin_tip","instance":"mounted"}`: read `world_frame`, not the local `frame`.
- `{"kind":"sketch","name":"pin_base","instance":"mounted"}`: read `solved_world` and require `projection.status=solved_pose_times_local`.
- `{"kind":"dependencies","name":"pin_tip","direction":"both"}`: check owners, inputs and consumers.

On the [housing](../assets/examples/bound_interfaces.iforge), use `{"kind":"interfaces","definition":"housing","mode":"compact","type":"cylinder","axis":"z"}`. Follow `next_offset`. Filtering does not narrow `resolution.count`. Require one stable local match before reusing `forge_script`. For example, `datum_axis(housing,faces(axis=z,radius=bore_d/2),u=x)` binds by design intent. Recheck after a diameter change. Never bind a transient world face or choose the first ambiguous candidate.

## Assemblies and clearance

Once a design contains an instance, all parts are definitions. Inspect solved instance names for world checks. On the [fixture](../assets/examples/fixture.iforge), build with `eval fixture.iforge --set lift=6 --save lifted.iforge --json`. Inspect the new file with `{"kind":"assembly"}`. Check `pin_b` moved by 6 mm and `pin_a` did not. Check degrees of freedom, joint limits and drift; a deliberate free spin is not necessarily a defect.

Use `{"kind":"interference","a":"base","b":"pin_b"}` for one pose. Zero distance alone cannot distinguish contact from penetration. For motion give explicit `pairs`, examine `first_issue`, `failed_ranges` and unresolved samples. Use `reach` for prescribed rigid travel or `path` for sweep checks. Samples do not prove continuous clearance or change the saved pose. Rebuild the intended pose for delivery.
