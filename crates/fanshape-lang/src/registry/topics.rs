//! The CLI index and detailed help are built from the same entries.
struct Topic {
    name: &'static str,
    summary: &'static str,
    details: &'static str,
}

const TOPICS: &[Topic] = &[
    Topic {
        name: "core",
        summary: "Parametric B-Rep solids: centered primitives and Boolean add, cut, intersect.",
        details: "Right-handed Z-up, mm, degrees. One closed solid per part. Use at=(x,y,z) OR z0=bottom. cyl(2,8) or cyl(d=4,h=8).\n\
            param t=6; part p=box(80,60,t) | fillet(vertical,3) | hole(d=8)\n\
            ? optional or alternative; | pipes a solid into a feature. For typed argument errors see error.argument (operation, parameter, expected, actual, example). Run doctor --json for the worker budget (default memory_mb=16384, timeout_ms=1800000); --budget FILE overrides those fields in the environment. For E_BUDGET check error.usage when present.",
    },
    Topic {
        name: "parts",
        summary: "Discover registered local CAD libraries and prepare existing parts for assembly.",
        details: r#"Read status: unregistered, disabled, unavailable and partial are not definitive misses; no_match requires ready sources. Search before modeling purchased components: fanshape parts search "motor" --json (all enabled libraries). For exact identifiers use --vendor and --pn. Check sources, status, shared_path and multiple_models. Inspect metadata and package variants with parts show ID --json. Use parts prepare ID [--variant RELPATH] --json for STEP/STP/BREP. If selection_required, choose --member N or --assembly and pass --sha256 from asset.sha256. Only a top-level forge_script declares the confirmed selection; verify fit separately (topic=assets).
Local CAD, no registry: parts subset assembly.step --sha256 HASH --members '@members.json' --out module.iforge --json. Use distinct positive global reference numbers, e.g. [1,3]; not node-local numbers. Requires every selected occurrence to pass full checks. Report excluded_ranges (inclusive), not aggregate verification. Keep the original file or bundle the pinned project.
With explicit user permission: library add PATH --json registers a directory or a UTF-8 JSONL/CSV index across projects. Verify with library list --json and a fresh search. See library --help for check, refresh, relocate, disable, enable, priority and remove. No network, model copies or implicit build dependencies. FANSHAPE_HOME overrides the user config directory."#,
    },
    Topic {
        name: "assets",
        summary: "Persistent digest-pinned CAD and project references, assemblies, BOM and portable bundles.",
        details: "",
    },
    Topic {
        name: "design",
        summary: "Prioritize constraints, choose evidence and recheck intent after changes.",
        details: "Start with the outcome. Separate required limits and interfaces from preferences. Record the unit, frame and source of critical dimensions. A measured feature is not a specified fit; keep estimates adjustable and ask if an unknown blocks a decision.\n\
            Model the controlling constraint first (function, interface, shape or available space). Use param for inputs, let or projected references for relationships. Allow for required access and intermediate states, not just occupied volume.\n\
            Use the smallest relevant check: compare summary dimensions and validation to the requirement; for local shape inspect faces or section. Check world poses and interference, including distance vs required gap. Use motion with explicit pairs for joints, reach for prescribed poses or path for bend and sweep geometry (topic=paths). Unchecked is not clear; samples do not prove continuous safety.\n\
            After an edit trace affected dependencies, exercise a representative parameter change on a copy, recheck preserved constraints and regenerate stale outputs. Report key results, assumptions and unverified limits separately. Export success is not file validation. See topic=views for visual review or topic=reconstruction for photos and drawings.",
    },
    Topic {
        name: "reconstruction",
        summary: "Recreate objects from photos, screenshots or drawings; compare views and verify design intent.",
        details: "Identify use, state, scale, frame and an asymmetric landmark across views. Map silhouettes, repeated features, openings, labels, layers, mounting and access directions. Separate specified/measured, derived, estimated and unknown facts. Parameterize estimates; ask only when uncertainty blocks a critical interface or function. Never invent hidden internals or scale a perspective photo as a drawing.\n\
            Use overrides first: LOD 0 envelope, LOD 1 basic shape and interfaces, LOD 2 major contours and functions, LOD 3 evidence-backed visible details, connections and appearance regions (default for replicas), LOD 4 internals, manufacturing features and tolerances only with engineering data. Not certification. For original designs follow function, not part count.\n\
            Anchor interfaces and dependent positions before details. Inspect the principal and at least one complementary PNG against the references. Compare proportions, counts, facing, occlusion and transitions. Correct discrepancies, repeat affected measurements and re-render with fixed direction, up, center, span and size per view (topic=views). If images cannot be read, visual review is unverified.\n\
            Name each intended region, pair and state. Check solved alignment, interference or compare for contact vs penetration or required clearance; deliberate gaps are valid. For routes verify both path endpoints and actual solid contacts at their respective ports, not incidental contact elsewhere. Use reach or motion for sampled access. Validity, zero freedom or zero distance alone cannot prove connection.\n\
            For coupled inputs test at least one non-default value, specified limits and relevant intermediate states. Recheck both changed and preserved relationships. Restore the intended design before delivery. Report pass, violation or unverified per requirement with measurements, assumptions and omissions; unchecked, uncertain, null or missing evidence never passes.",
    },
    Topic {
        name: "parameters",
        summary: "Expressions, dependencies, incremental edits, rebuild profiling and recovery.",
        details: "param width=80; let span=width-20; part p=box(width,40,6). # comments. Forward references OK; no cycles. + - * / ^ pi sqrt sin cos tan abs min max; trig takes degrees. Pure let r(t)=10+cos(5*t) or let f(u,v)=(u,v,u*v): 1..2 local numbers, return number or pair/triple. Capture numeric declarations; positional calls only, no recursion or geometry in functions. Pass function names to profile, path or surface (topic=profiles).\n\
            For solids use template bar(a,b,r)=sweep(circle(r),path([a,b])); part beam=bar((0,0,0),(90,0,15),4). 1..12 positional numbers or numeric pairs/triples; numeric captures, pure math and registered geometry only. No nested templates, assets, assembly or recursion. 65536 expansion visits. See topic=patterns for explicit tables.\n\
            See profile.definitions for rebuild reason, feature_count, reused_features, features.rows (self_ms excludes nested feature calls; inclusive_ms includes them). Up to 256 rows per build; check omitted_feature_calls. Worker time excludes startup, transport and export. This does not change validation or revision semantics.",
    },
    Topic {
        name: "profiles",
        summary: "Datums; extrude, revolve, loft, sweep; function curves and surfaces.",
        details: "Use built-in primitives for analytic shapes. For freeform geometry pass a named pure function, not a sampled list. Ranges are explicit (start,end), trig in degrees.\n\
            let rim(t)=(6*cos(t),4*sin(t)); part disk=extrude(profile(rim,t=(0,360)),3). XY profile adds a straight closing edge if needed.\n\
            let wind(t)=(9*cos(t),9*sin(t),t/60); let route=path(wind,t=(0,720)); part coil=sweep(circle(0.8),route). Path or guide: XY/XYZ, no closing line. On residual seam rotation use the suggested twist total.\n\
            let wall(u,v)=(5*cos(u),5*sin(u),v); part post=surface(wall,u=(0,360),v=(0,8),cap=true). Default natural closure via periodic seams or poles; cap=true closes planar openings only. Instead use thickness=1 to offset an open face along dU cross dV (negative reverses); neither option permits an open part.\n\
            Optional tol=0.01 mm targets cubic spline fitting. Inspect validation.<part>.fits for max_sample_error, intervals and periodic axes. Sampled, not a continuous bound. On budget errors reduce span or frequency or increase tol.\n\
            let mount=datum((10,20,30),u=x,v=y,space=world); let seat=datum_relative(mount,offset=(5,0,0),axis=y,angle=90). Offset and rotation axis use base-local coordinates; rotate about the local origin then offset, degrees, right-handed. datum_align(local,target) gives target * inverse(local), a rigid placement aligning all axes, NOT an assembly constraint or an automatic face-normal flip. Use world poses or definition-to-world mappings for place.frame, definition-local frames for sketches/sections, endpoint-local fa/fb for joints. Direction inputs (u,v,xdir,relative axis) accept x/y/z or nonzero numeric triples; u and v must be perpendicular. Origin and offset are numeric triples, not directions. Use space=world, space=part,owner=pin or space=instance,owner=pin_a. Default consumer_defined. Check datum_warnings; mismatches never convert coordinates. Named datums (including unused) are validated, computed origins within +/-1e9 mm; evaluator budget 128 nested / 4096 distinct calls. Inspect kind=datums for a named frame and solved projection (topic=scene).\n\
            datum_plane(part,selector,u?) uses the outward plane normal and centroid; datum_axis(part,selector,u?) uses an analytic cylinder axis oriented by axis if given. Use faces(...) on a named definition in local coordinates. Require one match per rebuild even with unique=false. For clocking supply perpendicular u; generated u is not intent. See inspect kind=interfaces.\n\
            Closed XY loops. ellipse(major,minor,angle=0) uses semi-axes in mm (major >= minor > 0) and degrees from +X. profile([(0,0),line((5,0)),arc((6,2),(5,4)),(0,4)]). extrude(profile,h,axis=z) starts at 0. pocket and revolve require local z=0. revolve uses (radius,height), angle=360, axis=z.\n\
            sweep(profile,path([start,line(end),arc(mid,end)])) uses local XY and a tangent spine. Initial X: project xdir normal to travel OR use guide=path(...) at equal arc-length fractions. twist adds signed rotation along travel (degrees, +/-1440). closed=true requires an explicit tangent return, matching frame and one fixed profile.\n\
            On open paths replace profile with [station(rect(6,3),0),station(rect(4,2),1)] (2..32 increasing fractions including 0 and 1, same ordered edges and arc spans); smooth=true eases shape changes, not twist.\n\
            loft([section(circle(4)),section(circle(2),datum((0,0,8)))],ruled=true) uses 2..32 sections. Loft sections and sweep stations need equal hole counts. One hole matches automatically; multiple holes match identical local curve ID sets or supply holes=[a,b] everywhere, one curve per hole in passage order. See topic=sketches for regions and inspection for section checks.",
    },
    Topic {
        name: "sketches",
        summary: "Constrain sketches, arcs and ellipses; project references, solve rigid groups, select regions and inspect draft or solved points.",
        details: "Local XY. let s=sketch([pt(o,0,0)],[scircle(c,o,4)],[fix(o,0,0),radius(c,5)]); part p=extrude(s,10). IDs are local. Optional origin,u,v or frame=datum(...) defines placement. Perpendicular u,v accept x/y/z or triples.\n\
            references=[project(id,sourceSketch,pointOrCurve),project_boundary(prefix,sourceSketch,loopCurve),project_edge(id,solid,edges(...))] creates read-only construction geometry. Boundary names prefix_originalID. Select one analytic line, circle, ellipse or trimmed arc. Endpoints: id_a/id_b, center: id_center, ellipse tip: id_axis. Oblique circles become ellipses; edge-on conics fail. No instance poses or file paths. Use an external single-solid definition for linked geometry.\n\
            sellipse and selliptic_arc take center and axis point IDs: their difference sets major radius and direction. initial seeds the minor radius. Drive major_radius, minor_radius and direction. equal_axes copies both radii, not orientation. Elliptic trims use eccentric anomaly, not polar angles. arc_length drives positive mm along sarc a to b (CCW unless clockwise=true), including major arcs.\n\
            Seeds are not constraints. rigid([a,b,curve]) preserves the initial shape including listed radii. Include two distinct positions; fix one point and drive direction to place. dx/dy are signed b-a. direction is degrees. tangent side=left|right for directed line, internal=true for circles. parallel/perpendicular/collinear/equal_length take segments; angle is directed from a to b. concentric accepts circular or elliptic curves. equal_radius is circular only. on_curve and midpoint take point,curve. symmetric uses a segment axis.\n\
            Read points.*.definition; deprecated world is not a solved pose. Active only: add instance to project through that solved pose into points.*.solved_world; require projection.status=solved_pose_times_local. Source points only, not downstream topology. No draft code/file or part with instance. Check ready, dof, movable, equations and profile_error even on success. Closed loops only; even depths are material. Select region(s,outerCurveId) for multiple regions before extrusion or loft (topic=profiles).",
    },
    Topic {
        name: "features",
        summary: "Machine holes, counterbores, countersinks, slots and pockets; lighten plates, shell, fillet or chamfer. For recognition see inspection.",
        details: "Pipe onto a solid. For hole/slot/pocket, at=(u,v) uses world workplane axes, not the translated part center. face: top(+X,+Y), bottom(+X,-Y), front(+X,+Z), back(+X,-Z), left(+Z,+Y), right(-Z,+Y). Feed inward.\n\
            Read error.argument.machining for the identified 1-based member, workplane, definition-local entry and outward normal. If changing hole(d=9) to an explicit cut, use cyl(d=9,h=...), not cyl(9,...), which takes radius. Recheck the depth and recess. Keep entry strictly inside material, clear of edges and openings. depth=through (default) or positive mm with intact floor. Use cut for openings. hole: cbore diameter with cbdepth, or csink diameter with included angle (default 90) and a straight bore below the cone. Slot length includes caps and must exceed width. pocket(rect(w,l),depth) uses local z=0.\n\
            Lighten one constant-thickness plate after through holes, before blind cuts or edge finishing. Flat parallel caps, perpendicular sides, lines and circles only. Use the same workplane axes (face=top by default). Example: part p=box(60,40,5)|hole(8)|lighten(wall=3,tool_r=2,ribs=path([(-30,0),(30,0)]),rib_width=4).\n\
            Reserve wall at the outer rim, hole_wall (default wall) at all inner loops. tool_r is the cutter radius. Pair ribs (one XY line/arc path or a list) with full rib_width. keep accepts one keepout(profile,at=...) or a list; allow for the entire protected footprint. Connect islands with ribs or replace depth=through with a blind depth. Check validation.<part>.lighten for actual volume reduction, not structural safety.\n\
            shell(t,open=top,side=inward): positive wall, inward keeps exterior, outward keeps cavity, sharp joins. open accepts a unique extreme face, faces(normal=(0,0,-1)) or [top,bottom]. Set tag=name for edge history (topic=selectors); repeat at positions via topic=patterns.",
    },
    Topic {
        name: "patterns",
        summary: "Linear, rectangular and radial arrays; translate, rotate, mirror and align.",
        details: "Use at=point, list or pattern (1..1024 distinct positions). Every tool must have an effect. linear starts at origin. grid spans dx,dy centered (total spans, not pitch). radial starts at angle=0 by default. Example: hole(d=5,at=grid(4,3,70,40)) (topic=features). rotate(axis,degrees); mirror plane normal; align(axis,min|center|max,value). Use topic=assembly for independent copies. For one connected part: template rib(x,h)=box(8,4,h,at=(x,0,0)); part p=fuse_rows(rib,[(0,8),(5,12)]). 1..64 explicit positional argument lists, add in order, no skipped rows. See topic=parameters.",
    },
    Topic {
        name: "selectors",
        summary: "Filter edges and faces by geometry, dimensions, direction and edge history.",
        details: "vertical horizontal top_outer top_inner bottom_outer bottom_inner top bottom all. edges(axis=z,length>20); type=line|circle|ellipse, major_radius/minor_radius filter elliptic edges, adjacent=plane|cylinder, from=tag matches any retained origin, unique=true requires one match. Numeric edge filters support < <= > >= =.\n\
            Shell openings: named extreme planes or faces(normal=z,area=120) with unique=true by default; use unique=false for all matches. normal is directed, axis unsigned; use x/y/z or a triple. Inspect query kinds edges and faces for candidates (topic=inspection). Never reuse IDs across revisions.",
    },
    Topic {
        name: "scene",
        summary: "Inspect datums, dependencies, definition interfaces, solved world projections, scene anchors and relationships.",
        details: "Active design only. Without part: {kind:datums,name?,instance?,offset?,limit?} and {kind:dependencies,name,direction?,offset?,limit?} need no face scan. Check entries[name].space and owner before reuse. Local frame projects to world_frame only via a compatible solved instance (projection.status=solved_pose_times_local). Dependencies are direct source and consumer edges (upstream|downstream|both). For paged queries limit 1..128, default 32.\n\
            Use {kind:assembly} instances[name].definition to identify the owner. {kind:interfaces,definition,mode:compact,type:cylinder,axis:z} returns definition-space forge_script candidates. Optional type=plane|cylinder, directed normal OR unsigned axis, radius, area, wires, centroid x/y/z, offset, limit. Filtering precedes paging; resolution counts broad matches on the complete definition. Omit mode for full evidence. Never reuse world selectors in source rules.\n\
            {kind:scene}, optional part focuses one visible part/instance. schema fanshape.scene.v1 uses mm, degrees, right-handed Z-up. frame maps object to world; anchors and bbox are world-space, not principal axes. semantic_anchors includes all planar mounting-face candidates (including oblique planes) and cylindrical axes with analytic axis points, not surface centroids. All functional intent is unverified; confidence=candidate. selector is an exact inspect query: pass it as query with part. resolution gives status, count and candidate geometry using the same face matcher. refined_selector with unique=true is emitted only if position/area/wires disambiguate now. No persistent topology IDs or feature identity; re-query after edits. Cylinder radius/axis alone may match multiple holes or bosses. Face IDs are revision-scoped evidence. relationships lists source-named mates, endpoints and residual/joint evidence; focused results may reference endpoints outside objects, resolve via an unfiltered scene. Geometry query failures propagate, never become empty candidates. Use bounds:[[xmin,ymin,zmin],[xmax,ymax,zmax]] to filter world boxes. interference:true checks candidate pairs exactly over the full filtered selection before offset/limit pagination. With --issues-only --json read interference.pair_counts and closest_separated for measured candidates only; contacts, penetration, uncertainty and errors stay visible. Omit the flag for anchors. Scene anchors are read-only. source_datums.entries retains source let names, resolved frame, operation and expression source_line; names are reusable as frame/fa/fb (topic=profiles). Read space/owner per entry; consumer_defined is unverified. source_datums includes all named datums even when part focuses objects. datum_align is a placement seed, not a solved moving-parent relation.",
    },
    Topic {
        name: "assembly",
        summary: "Reuse instances, solve mates, check world poses, degrees of freedom and redundancy.",
        details: "part pin=cyl(2,10); instance a=place(pin); instance b=place(pin,at=(10,0,0)); mate anchor=ground(a); mate join=mate_point(a,b,(0,0,5),(0,0,-5))\n\
            instance pins=place_array(pin,positions=grid(100,100,990,990),fixed=true) creates independent members pins_1_1 etc. Grid uses centered spans; linear(n,step), radial(n,r,angle=0) and explicit XY/XYZ lists use pins_1 etc. Offsets use the optional frame; fixed defaults to false. Use the root for selection, a member for mates. Use eval --summary --profile --json or paginate assembly, bom and scene via offset/limit and next_offset. BOM groups each page of occurrences.\n\
            Use mate_plane(a,b,da,db,pa?,pb?,offset?,flip?) or paired fa=...,fb=... instead of points and directions. mate_frame locks all axes; mate_distance constrains point distance. Any instance makes all parts definitions only. Query/export by instance name. place rotates about local origin (axis z by default, degrees), then translates, or use frame=datum(...) / datum_relative(...) / datum_align(local,target) (topic=profiles). Check declared datum space and owner; place consumes a datum as definition-to-world placement. Ungrounded poses are seeds, not dynamic links to a moving parent. pa,pb local points (default origins); da,db local directions x/y/z or triples. Plane normals oppose; axis and parallel directions agree; flip=true reverses this. Plane offset and mate_offset measure B minus A along A direction in mm; mate_offset does not align. Angle 0..180 degrees.\n\
            Inspect {kind:assembly,expanded?:false} (omit expanded to include rigid groups, relationships and leaves) for poses, color_rgb, drift_dof, dof, redundant mates and residuals; part focuses an instance. Ground floating components as needed. Verify critical pairs separately via interference (topic=validation); see topic=motion for joints and measurements. Without part or paging, use measurements to inspect solved local points and axes. With --issues-only --json, all_reported_grounded describes only the reported instances, not a verified mechanism. coverage gives global ground, isolated ground, joint and component counts, independent of the page.",
    },
    Topic {
        name: "motion",
        summary: "Revolute, prismatic, cylindrical, spherical and planar joints; limits, synchronized drives and discrete interference.",
        details: "mate hinge=revolute(base,arm,fa=datum((5,0,0)),angle=30,angle_limit=[0,120]). fa,fb are local frames (default identity). B relative to A: travel along Z, x/y in plane (mm), right-handed angle about Z (deg), spherical Rz(yaw) Ry(pitch) Rx(roll), pitch strictly inside +/-90. Omit coordinates for free DOF. Optional [min,max] limits per coordinate. See topic=assembly; read mates[name].joint.coordinates.\n\
            Read-only query: {\"kind\":\"motion\",\"steps\":5,\"duration\":2,\"drives\":[{\"joint\":\"hinge\",\"coordinate\":\"angle\",\"from\":0,\"to\":120}],\"instances\":[\"arm\"],\"pairs\":[[\"arm\",\"stop\"]]}\n\
            2..128 samples including endpoints; duration in positive seconds. 1..16 distinct drives override script coordinates. Use rate per second instead of to. instances filters returned poses only (pose bytes budgeted); steps x pairs <=128. No pairs means unchecked. Check first_issue, failed_ranges and remaining DOF; indices start at 0. coverage distinguishes the number linked to drives from moved_from_saved across solved samples. Samples never commit or certify continuous clearance.",
    },
    Topic {
        name: "paths",
        summary: "Sample temporary rigid movement (reach); analyze path bends, section orientation and sweep clearance (path).",
        details: r#"Use motion for joint solves; reach does NOT enforce mates.
Use compare objects and gap rules (topic=reference): 2..16 IDs, active parts, solved instances or pinned external members. Check every moving ID against all others outside the group. After initial alignment, each pose transforms the original group in world space, never cumulatively. Alternatives: {"type":"rotate","origin":[5,0,0],"axis":[0,0,1],"angle":90,"steps":9} (degrees, ±1440); {"type":"poses","poses":[{"origin":[0,0,0]},{"origin":[0,0,5]}]} (optional u,v; no interpolation). 2..128 samples including endpoints; samples × moving × obstacles <=128. Read first_issue, min_measured_clearance, failed_ranges and unresolved_ranges (inclusive, zero-based), frames[].pairs. Unchecked or uncertain is not clear. No continuous proof.
For a single sweep (optional move/rotate/align) use part or instance, world coordinates, optional 1..15 distinct neighbors for fixed B-Rep gap checks. See segments (mm, curvature 1/mm, straight radius=null), failed_segments, unresolved_segments around the limit, envelope, pairs. Frames: 2..128 uniform arc-length samples (default 9) plus joins and stations; normal=tangent, u=section X, twist_deg commanded, roll_deg relative to parallel transport (wrapped ±180). Design frames, not measured sections. endpoints.start/end report section_normal and, for a placed sweep, whole_solid_projection (mm, in the endpoint frame and world axes relative to that origin). Axis-aligned extensions alone do not identify a bad endpoint. For function paths type=spline, min_radius uses sampled curvature; check frames[].curvature, fits and unresolved_segments. A witnessed violation fails; samples alone cannot establish a pass."#,
    },
    Topic {
        name: "inspection",
        summary: "Read active or external STEP/STP/BREP: features, adjacency, faces, edges, section and independent export checks. Active pairs: distance and interference.",
        details: "Query forms below are shorthand; send a JSON object, omit unused fields, never null. On one active part/instance or external member: structure, relations and thickness (topic=structure), features and adjacency. IDs scoped to revision/part or digest/member. Pages: offset 0, limit 1..128 (default 32); follow next_offset until null.\n\
            {kind:features,type?,subtype?,detail?,unique?,offset?,limit?} recognizes geometry, unlike machining topic=features. Subtype matches kind within type: hole(through|blind|counterbore|countersink), slot(obround|rectangular), pocket(polygonal|profile), step(linear|shoulder), pattern(linear|rectangular|circular); or type=plane|cylinder|boss. Counts cover the solid. Compound hole: diameter=small, depth=total, recess_diameter/depth, angle_deg=included, termination=through|blind. Axis from start to end in mm. Pattern members match hole IDs. Slot length includes caps. Linear step height is shorter leg; shoulder height is radial. Plane datum=(origin,u,v); centroid need not lie inside. detail=true gives evidence for uncertain cylinders and world contour for closed cuts.\n\
            {kind:adjacency,face?,offset?,limit?} returns neighbors and shared edges. Negative loop edge IDs mean reversed. Elliptic edges give major_radius, minor_radius, major_direction, start_param_deg and sweep_param_deg. Also on active geometry or an external member: {kind:faces,type?,normal?|axis?,radius?,x?,y?,z?,area?,wires?,unique?} (x/y/z filter centroid), {kind:edges}, {kind:section,axis?,offset?} (default Z, 0 mm).\n\
            Active only: {kind:lighten} gives ordered per-operation pocket counts and volume changes for one part (topic=features); {kind:interfaces,definition,mode?,type?,normal?|axis?,radius?,area?,wires?,x?,y?,z?,offset?,limit?} (mode=compact or full, default full), {kind:datums,name?,instance?} and {kind:dependencies,name} (topic=scene); {kind:scene} returns stable world/object frames, semantic anchors and assembly relationships for Agent spatial reasoning; {kind:distance,a,b}, {kind:interference,a,b}, {kind:acceptance,checks}, {kind:trial,candidates,checks} or {kind:study,cases,checks?,rigid?,interference?,measurements?} (topic=validation), {kind:assembly} (topic=assembly), {kind:motion,...} (topic=motion). Sketch: {kind:sketch,name,instance?}; see topic=sketches for draft input.\n\
            For read-only verification of written STL/STEP/BREP files, see query.kind=export (topic=export).",
    },
    Topic {
        name: "reference",
        summary: "Page external CAD occurrences and compare aligned parts, instances or digest-pinned STEP/BREP members read-only.",
        details: r#"Large STEP: inspect with {kind:tree} first (source product links only, no geometry). Use {kind:node,path:[root_label,usage_label,...],reference?:{member?,verify?,detail?}} or preview --node ROOT/USAGE/... for targeted transfer. Omitting the reference object requests an unchecked node page; set verify explicitly inside reference. Their member numbers are local; only full reference results give asset() selectors. Do not infer occurrence numbers from source paths.
Use {kind:batch,queries:[{kind:tree},{kind:reference,...},...]} for 1..64 tree, node and reference queries in one snapshot. Results and errors stay in request order. Optional --cad-cache DIR is a private writable project cache for tree, reference, preview, pinned CAD assets and definition-local display meshes in eval/export. Distinct from layout --cache; never substitute display for delivery checks. --profile --json includes phases; --jobs 1 is serial.
Large STEP display and reference reads can partition across isolated readers. Workers read proven dependency subsets, falling back to full readers and then serial. Profile step_parsed_entities and step_subset_fallbacks. Separate from engineering imports and delivery verification. Optional --member-timeout-ms N for verifying reference/node/batch only: isolated per-member check including detail, positive milliseconds within total timeout. E_CHECK_TIMEOUT means status=indeterminate. Continue other rows; retry without the limit. No approval, no cached timeout.
File and occurrence storage use resource budgets, hierarchy depth 32, 50000 topology visits/member. Only transferred geometry: check asset.roots/transferred. path=child indices, name optional, location=accumulated 3x4 matrix. Bounds already in file space. Offset starts at 0; limit defaults to 8, max 16 (64 with verify=false). Follow next_offset with the returned asset.sha256.
Use query.member instead of pagination; 1-based occurrence IDs. Optional detail: one shape query from topic=inspection. Check members[].status: verified (default deep check), unchecked, reference_only (e.g. shell), unavailable (see error). No aggregate certification.
2..16 unique IDs, up to 4 files/256 MiB total. Use active part or solved instance, or file + SHA-256 + reference member (revalidated). Optional to and from frames: origin in mm, optional perpendicular u,v triples. Apply to * inverse(from) to existing world/file coordinates, identity defaults. No scale, reflection or auto-flip.
Omit pairs for all; max 64. Check state, distance, closest (one witness pair, not penetration depth), common_volume, volume_error and meets_clearance. Penetration fails, contact meets zero only. Null = unresolved (uncertain, failed or within length_tolerance of a positive threshold). keepout_bbox is the bounding box expanded by clearance, not proof. Fixed poses only. No imports, commits or export changes."#,
    },
    Topic {
        name: "structure",
        summary: "Find coaxial segments, hole systems, symmetry and repetitions; query relations and local wall thickness.",
        details: "Read one active part/instance or external STEP/BREP member (topic=inspection). {kind:structure,mode?:compact|full} returns datums, coaxial segments, hole_systems (families, patterns and independent_centers), symmetries, repetitions, candidates and limitations. World mm/degrees. Full also checks up to 32 solid transforms and samples 64 wall points. Feature symmetry does not imply solid_check=verified. Check partial and limitations. Candidates are not fit specifications.\n\
            {kind:relations,type?:coaxial|symmetry|hole_system|repetition|thickness,id?,mode?,detail?,unique?,offset?,limit?}; detail includes evidence, limit 1..128, default 32. Use id with mode=full to check one symmetry beyond the batch budget. Compound bore arrays reference folded axes via family.coaxial_refs; inspect relations for individual segments. IDs scoped to revision/part or digest/member.\n\
            {kind:thickness,face:1,point:[x,y,z]} measures the first continuous material interval along the inward normal. Or omit point and request samples 1..256, optionally restricted to a face. min_sampled is not a global bound. Do not infer manufacturing history. Transfer verified dimensions into an independent design and verify clearance (topic=validation).",
    },
    Topic {
        name: "validation",
        summary: "Topology, interference, named acceptance checks and read-only parameter trials.",
        details: "One closed, finite, positive-volume solid per part. Builds check topology, self-intersection, measurements and feature constraints before commit. Inspect validation for numerical estimates and warnings, not manufacturing tolerances.\n\
            Use two active names a,b without part: distance gives minimum distance; interference distinguishes separated, contact, penetrating and uncertain at one pose using distance (mm), common_volume and volume_error (mm³). Contact is tolerance-limited; zero distance alone does not rule out overlap. For joint samples see topic=motion. Failed builds do not commit; export failures are independent (topic=export).\n\
            Read-only acceptance: 1..128 distinct check ids (1..128 bytes), up to 64 unordered pairs of visible solid names at one solved world pose. clearance requires minimum (0..1e9 mm); zero allows separation or contact but not penetration. contact requires actual contact anywhere, not a specific face. Only status=pass meets every check. Review results by id: violation takes priority over unresolved. Missing objects, incomplete evidence and separated gaps within length_tolerance of the limit do not pass. Repeat after edits; no check is stored.\n\
            Additional acceptance types: distance_range needs range:[min,max] in mm and forbids penetration. For assembly-local anchors use point_distance with optional pa,pb (default origins), projected_displacement or axis_offset with da in A, axis_angle with da,db or signed_angle with da,db,normal. Directions are triples. Each needs inclusive range in mm or degrees. Pair offset with angle; verify the chosen anchors against real interfaces.\n\
            Read-only study: 1..16 cases [{id,set}] from the same base. Use checks, rigid (up to 64 visible solid names whose local definitions must stay fixed), and/or interference:true (no penetration across 2..128 visible solids, max 256 overlapping bounds per case). Optional measurements are up to 64 frame observations without range. Up to 128 requirements per case and 512 requirements plus observations overall; trial surface pair budget applies. Check cases[].status, complete, results, measurements, warnings and interference. E.g. {\"kind\":\"study\",\"cases\":[{\"id\":\"up\",\"set\":{\"lift\":6}}],\"rigid\":[\"pin_b\"],\"interference\":true}. Discrete evidence only.\n\
            Read-only trial: use the same checks for 1..16 candidates, each with a distinct id (same rules as checks) and a nonempty numeric set. Up to 512 checks and 256 pair measurements across all candidates. Each rebuild starts from the same source and pinned inputs, never a previous candidate. No output files or edits. Read candidates in request order: build_failed has error and no results; a valid build can still be violation or unresolved. Only pass meets all named checks. geometry.samples shows up to 8 differing solid summaries, not a proof of shape equality.",
    },
    Topic {
        name: "views",
        summary: "PNG camera, isolation, cutaways, markers and fixed-scale comparisons; .fscene handoff.",
        details: r#"preview FILE.step --cad-cache DIR --out preview.png --view iso --size 1024 --profile --json draws STEP/STP/BREP without a design. Use --selection member_N (repeatable) or --preview controls. Default 0.05 mm, three standard passes plus up to two recovery passes on missing or off-target definitions. Check recovered, improved, quality.unmet_members and mesh_diagnostics. Use final_mesh.source and final_mesh.evidence for actual local refinements; rejected recovery candidates do not describe the displayed mesh. Null error evidence is unknown. --show-partial draws residual surfaces in magenta, never with --quick. selected = meshed + partial + undrawable. Incomplete parts stay in failures and never count as meshed. Optional --quick uses a separate, single-pass 0.5 mm display cache only. --redraw bypasses the final image cache while reusing geometry and meshes. Check complete, failures, meshed, unverified and quality.met_target; verified is always false. No valid drawable object is an error. See topic=reference for source nodes.
Orthographic direction points TOWARD the viewer. Optional up, not parallel; omit named view. For comparable keyframes use the same center (world mm), span (full image width in mm), direction and size. Otherwise fits each image. Use actual parameter edits for solved poses; offsets are visual translations only.
Save reusable JSON with --preview '@view.json'. Use hide OR isolate. ghost blends only the nearest ghost surface. colors maps selectors to RGB bytes; offsets maps selectors to xyz mm. Use visible leaves, rigid paths, solved place_array roots and definitions (def:NAME). Single leaf overrides group or array, then definition, then palette. Unknown selectors fail unless ignore_unknown:true (warnings); empty views fail. labels:false hides view text. background:[248,248,242] sets paper RGB.
clip:{"normal":[0,1,0],"offset":0} keeps dot(unit(normal),p)<=offset without caps by default. Optional objects:["housing"] restricts clipping using the same selectors. Add cap:true and optionally fill:[230,191,117] or hatch:true for display-only section bands; ambiguous contours fail rather than being filled. markers: up to 64 world points overlaid even if occluded. Use section, distance or interference for actual evidence.
.fscene is a derived JSON scene: world-space triangles, RGB, object-to-world frames and declared relationships. Optional normals[i][j] is the world-space unit normal at triangles[i][j]; preserve distinct normals across creases. Use flat facets if absent. Do NOT reapply transforms. Not editable or validated B-Rep. See topic=export for file checks."#,
    },
    Topic {
        name: "export",
        summary: "Save source, exact CAD, meshes, .fscene and previews; verify STL/STEP/BREP, compare material and interfaces.",
        details: r#"Up to 16 outputs; create directories first. STEP/STP/BREP are independently read back against the selected build before publication. Require exchange_checks[].verified and published. --skip-verify is for debug only, never delivery. --issues-only --json omits successful details. Use new names: existing targets may be replaced, but not the loaded input. .iforge always saves the full source. part filters only geometry and previews by visible part/instance (topic=assembly).
.step/.stp and .brep exact, .stl mesh, .png quad (default)/front/back/left/right/top/iso, size 128..2048 (default 1024). PNG and STEP color by sorted visible name before filtering; BREP/STL omit styles. See topic=views for PNG-only preview controls and .fscene JSON. Profiling reports profile.outputs: elapsed_ms, triangulation_ms and remaining export_ms. Failed paths have null phase times.
PNG/STL/.fscene adaptively mesh independent copies (0.05 mm target, up to three passes). Read mesh_quality[] by path: estimated_mm is sampled, not a bound; null means unknown. Check met_target, warnings, attempts, triangles and fallback_corners. A usable mesh can be delivered with warnings. Layout uses cached 0.5 mm meshes, no retries. STL stores facet normals, not shading normals.
The export check examines actual binary STL bytes, triangles, normals, edge counts and components (exact float32; no welding). STEP/BREP checks transfer and individual solids. Use offset/limit for STEP/BREP member and pair pages after full verification. File and mesh storage use resource budgets. Convert .fscene to a new OBJ/MTL directory with obj scene.fscene NEW_DIR --json. Comparisons check count, dimensions, position and volume, not shape identity.
Optional STEP/BREP comparison only: add material:true and/or interfaces:[{id,part,face,tolerance}] to query. material checks both solid volumes minus their intersection (mm³, threshold 1e-10 + 1e-6 * own volume, integration estimates). For orientation errors a conservative_subset may confirm both limits using a smaller intersection, charging all discarded material to both comparisons. Check primary_error. Insufficient bounds and empty intersections without confirmed separation are unresolved. Small volume differences cannot certify fit. For 1..64 unique IDs select one source face per rule in world space: visible part/instance, face.type plane or cylinder, faces filters (x/y/z are centroids). tolerance >= 1e-6 mm bounds centroid distance, cylinder radius and axis-end differences. Also checks direction, area, wire count and cylinder side. Not trimmed boundary identity.
Require verified and checks.evidence_match=true. Inspect evidence.candidates and evidence.pairs, NOT the summary assignment. If no complete pairing is possible the check fails; ambiguity, insufficient evidence or budget (64 candidate pairs, 256 interface readings, 1048576 face visits) can leave evidence null/unchecked.
Read verification_scope=file|mesh|geometry|summary|enhanced and status=verified|warning|failed|unchecked even on successful calls. verified applies only to that scope. checks.summary_match (legacy source_match) never proves local geometry, interface positions or intent. Check unchecked and limitations. STL mesh_class=single_closed_component|multiple_components|edge_defects|unchecked describes topology only; no manufacturing certification."#,
    },
];

// Keep command syntax separate from the shared signatures and engineering limits.
fn instructions(name: &str) -> &'static str {
    match name {
        "core" => {
            r#"fanshape spec --topic NAME requires no model. Use eval FILE --patch FRAGMENT --save NEW.iforge for additions (topic=parameters). Read-only: fanshape inspect SOURCE --query '{"kind":"features"}' --json. Use only the query object, not an envelope; pass --part separately. Read --json for full precision. Use --query '@checks.json', --preview '@view.json' or --asset-updates '@updates.json' for UTF-8 files. With eval/export/lint/inspect, --issues-only --json keeps problems and counts rather than passing evidence (omit --summary)."#
        }
        "assets" => {
            r#"inspect pin.step --query '{"kind":"reference"}' --json gives verified occurrence numbers and forge_script. external pin=asset("pin.step",member=1,sha256="<64 hex>"); instance p=place(pin). Paths are relative to the declaring file or --base-dir for inline code. For projects use part="name" or assembly=true. Read-only: interfaces, datum_plane/axis, project_edge, not booleans. Static mates: paired fa/fb replace points/directions. For a group leaf use child="path"; project with datum_child(group,"name"). Inspect assets, asset_diff and bom; verify changes before eval --asset-updates '<object>' --save NEW.iforge. Inspect a definition with --query '{"kind":"definition","name":"pin","detail":{"kind":"faces"}}'. Use --part or repeat --selection. Export with export SOURCE --bundle NEW_DIR. Prepare eval SOURCE --cache DIR before --mode layout --cache DIR; layout is read-only and unverified. Rebuild exact for delivery."#
        }
        "reconstruction" => {
            r#"Example for a local fixture.iforge: render two fresh views, check the seated collar, then inspect the lifted copy. Keep the original.
export fixture.iforge --out oblique.png --size 768 --preview '{"direction":[1,-2,1],"center":[0,0,0],"span":110}' --json
export fixture.iforge --out top.png --size 768 --preview '{"direction":[0,0,1],"center":[0,0,0],"span":110}' --json
inspect fixture.iforge --query '{"kind":"interference","a":"base","b":"pin_b"}' --json
eval fixture.iforge --set lift=6 --save trial.iforge --json
inspect trial.iforge --query '{"kind":"interference","a":"base","b":"pin_b"}' --json"#
        }
        "parameters" => {
            r#"Each invocation starts fresh. eval p.iforge --set width=90 --save v2.iforge --no-overwrite --json replaces the whole param expression with a literal; keep formulas in let. Repeat --set only for distinct names. JSON object keys must be unique.
eval v2.iforge --patch 'extend p | hole(d=4)' --save v3.iforge --json adds param/let/template/part or extends each old local part once with one or more | calls. New assembly definitions are unplaced. No replacement, instance/mate/external edits or mixing with --code, --set, --base-dir, --asset-updates, layout, --cache or --bundle. Preserve the input; reopen a saved version for recovery.
inspect v3.iforge --query '{"kind":"source","name":"p"}' --json reads one local declaration; follow next_offset with offset on the same file. Check edit.patch_line and edit.source_line on errors. Use --profile --json for timings."#
        }
        "motion" => {
            r#"For a joint drive from guide.travel to indicator.angle, add "couplings":[{"source_joint":"guide","source_coordinate":"travel","joint":"indicator","coordinate":"angle","ratio":3,"offset":0}]. Target = ratio * direct source + offset; no chains, repeated targets or zero ratios. Up to 16 drives including derived ones. This is a prescribed coordinate, not gear contact.
assembly or motion: "measurements":[{"id":"lift","type":"projected_displacement","a":"base","b":"slide","da":[0,0,1],"range":[0,60]}]. Local pa/pb default to origins. point_distance (mm), projected_displacement (B-A along local da in mm), axis_angle (da,db only; unsigned 0..180 deg) or signed_angle (add A-local normal; projected right-handed -180..180 deg, unstable projection unresolved). Use nonzero triples. Up to 64 unique IDs and 2048 samples. Check measurement_summary and measurement_counts separately from interference. No inclusive range means measured, not pass. Failed frames remain unchecked. Use first_measurement_issue and --issues-only --json to locate violations."#
        }
        "sketches" => {
            r#"Use inspect SOURCE --query '{"kind":"sketch","name":"s"}' --json for a draft. Add instance in the query for a solved projection. Do not put code/file inside --query."#
        }
        "paths" => {
            r#"Use inspect SOURCE [--part NAME] --query '<object>' --json. Omit SOURCE only for all-file reach.
inspect clearance-route.iforge --query '{"kind":"reach","objects":[{"id":"a","part":"traveler"},{"id":"b","part":"stop"}],"moving":["a"],"trajectory":{"type":"translate","delta":[0,24,0],"steps":7},"clearance":0.5}' --json
inspect clearance-route.iforge --part track --query '{"kind":"path","min_radius":12,"samples":5,"neighbors":["stop"],"clearance":1}' --json
Use --query '{"kind":"path","name":"route"}' for the centerline alone."#
        }
        "reference" => {
            r#"inspect a.step --query '{"kind":"tree"}' --cad-cache cad-cache --profile --json
inspect a.step --query '{"kind":"reference","offset":0,"limit":8,"verify":false}' --json
inspect a.step --sha256 '<digest>' --query '{"kind":"reference","member":1,"detail":{"kind":"faces"}}' --json
Use --sha256 to pin each page. Set member in the query instead of --member.
inspect design.iforge --query '{"kind":"compare","objects":[{"id":"a","part":"body"},{"id":"b","file":"a.step","sha256":"<digest>","member":1,"to":{"origin":[0,0,10]}}],"pairs":[["a","b"]],"clearance":0.5}' --json (omit design.iforge for files only)."#
        }
        "inspection" => {
            r#"inspect SOURCE --json reads a design or STEP/STP/BREP (strict: one or more solids within the resource budget). For a design add --part NAME if needed. For external files choose --member N (1-based) and optionally pin --sha256 DIGEST. Use --query '{"kind":"faces"}' for a shape query. See topic=reference for mixed files and comparison."#
        }
        "validation" => {
            r#"Use lint SOURCE --json separately. Use --issues-only --json to retain all failures, unchecked and unresolved results. --query accepts @file. For a saved design: inspect fixture.iforge --query '{"kind":"acceptance","checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json. A successful exit is not an acceptance pass.
Try parameters before saving: inspect fixture.iforge --query '{"kind":"trial","candidates":[{"id":"rest","set":{"lift":0}},{"id":"bad","set":{"diameter":0}},{"id":"lifted","set":{"lift":6}}],"checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}' --json. To keep the lifted candidate, run eval fixture.iforge --set lift=6 --save lifted.iforge --no-overwrite and repeat acceptance on the new file."#
        }
        "views" => {
            r#"Add --preview '{"direction":[1,-2,1],"center":[0,0,0],"span":120,"ghost":["base"],"colors":{"pin":[220,80,40]},"markers":[[12,0,2]]}' to eval or export with --out review.png. PNG only; --part selects first."#
        }
        "export" => {
            r#"Use export SOURCE --out PATH or eval SOURCE --out PATH. Add --no-overwrite to protect existing --out and --save files. Use distinct targets outside cache and bundle directories. Optional --profile --json. Inspect written STL with inspect part.stl --query '{"kind":"export"}' --json. For STEP/BREP use inspect scene.step --against scene.iforge [--part NAME] --json. For stronger checks: inspect scene.step --against scene.iforge --query '{"kind":"export","material":true,"interfaces":[{"id":"seat","part":"base","face":{"type":"plane","normal":"z"},"tolerance":0.01}]}' --json. Omit query.compare with --against. Optional --sha256 pins the file; provenance is unknown across invocations. Check exports and failures for files, delivery_failures for cache and bundle directories. Retry failed targets only from the newly saved source or repeat the original inputs and overrides. Use new directories."#
        }
        _ => "",
    }
}

pub(super) fn guide(name: &str) -> Option<String> {
    let topic = TOPICS.iter().find(|t| t.name == name)?;
    let mut text = format!("{}: {}", topic.name, topic.summary);
    for section in [instructions(name), topic.details] {
        if !section.is_empty() {
            text.push('\n');
            text.push_str(section);
        }
    }
    if name == "core" {
        for t in TOPICS.iter().filter(|t| t.name != name) {
            text.push_str(&format!("\n{}: {}", t.name, t.summary));
        }
    }
    Some(text)
}
