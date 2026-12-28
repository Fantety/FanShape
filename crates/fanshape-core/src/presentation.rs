//! Display overrides apply to independent PNG meshes only. The renderer handoff
//! uses unmodified world triangles, including when both are written together.
mod section;
use crate::mesh::{MeshTarget, PlacedMesh};
use crate::{Engine, Kernel, MESH_TOL, MeshQuality, Timer};
use fanshape_kernel::{
    CornerNormals, Point3 as P, ShapeSummary, StyledShape, Triangle,
    geometry::{Frame, along, cross, norm, unit},
};
use fanshape_lang::{Error, Result, invalid};
use fanshape_render::Display;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preview {
    direction: Option<P>,
    up: Option<P>,
    center: Option<P>,
    span: Option<f64>,
    isolate: BTreeSet<String>,
    hide: BTreeSet<String>,
    explode: Option<f64>,
    ghost: BTreeSet<String>,
    colors: BTreeMap<String, [u8; 3]>,
    offsets: BTreeMap<String, P>,
    clip: Option<Plane>,
    labels: Option<bool>,
    background: Option<[u8; 3]>,
    ignore_unknown: bool,
    markers: Vec<P>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plane {
    normal: P,
    offset: f64,
    #[serde(default)]
    objects: Option<BTreeSet<String>>,
    #[serde(default)]
    cap: bool,
    #[serde(default)]
    fill: Option<[u8; 3]>,
    #[serde(default)]
    hatch: bool,
}
impl Plane {
    fn applies(&self, name: &str) -> bool {
        self.objects
            .as_ref()
            .is_none_or(|names| names.contains(name))
    }
}
impl Preview {
    pub(crate) fn mark_incomplete(&mut self, name: &str) {
        self.colors.insert(name.to_owned(), [255, 0, 184]);
    }
    pub(crate) fn custom_camera(&self) -> bool {
        self.direction.is_some()
    }
    pub(crate) fn exploded(&self) -> bool {
        self.explode.is_some()
    }

    fn camera(&self) -> Result<Option<(P, P)>> {
        let Some(dir) = self.direction else {
            if self.up.is_some() {
                return Err(invalid("preview.up requires direction"));
            }
            return Ok(None);
        };
        let dir = unit(dir).ok_or_else(|| invalid("invalid preview direction"))?;
        let up = self.up.unwrap_or(if dir[2].abs() > 0.999 {
            [0., 1., 0.]
        } else {
            [0., 0., 1.]
        });
        let up = unit(up).ok_or_else(|| invalid("invalid preview up"))?;
        if norm(cross(up, dir)) < 1e-6 {
            return Err(invalid("preview up and direction must not be parallel"));
        }
        Ok(Some((dir, up)))
    }
    pub(crate) fn validate(&self, view: &str) -> Result<()> {
        if self.explode.is_some_and(|v| !(0.0..=1e9).contains(&v)) {
            return Err(invalid("explode must be a nonnegative distance in mm"));
        }
        if self.camera()?.is_some() && view != "quad" {
            return Err(invalid("omit named view when using preview.direction"));
        }
        if self.center.is_some() != self.span.is_some()
            || self.span.is_some_and(|s| !(1e-6..=1e9).contains(&s))
        {
            return Err(invalid(
                "provide both preview.center and span (1e-6..1e9 mm)",
            ));
        }
        if !self.hide.is_empty() && !self.isolate.is_empty() {
            return Err(invalid("use preview.hide or isolate, not both"));
        }
        if self
            .clip
            .as_ref()
            .is_some_and(|c| unit(c.normal).is_none() || c.offset.abs() > 1e9)
        {
            return Err(invalid("invalid preview clip normal or offset"));
        }
        if let Some(c) = &self.clip {
            if c.objects.as_ref().is_some_and(BTreeSet::is_empty) {
                return Err(invalid(
                    "clip.objects cannot be empty; omit for all objects",
                ));
            }
            if !c.cap && (c.fill.is_some() || c.hatch) {
                return Err(invalid("clip.fill and clip.hatch require clip.cap=true"));
            }
        }
        if self.markers.len() > 64
            || self
                .markers
                .iter()
                .chain(self.offsets.values())
                .chain(self.center.iter())
                .flatten()
                .any(|x| x.abs() > 1e9)
        {
            return Err(invalid(
                "preview supports up to 64 markers and coordinates within +/-1e9 mm",
            ));
        }
        Ok(())
    }
    pub(crate) fn pixel_mm(&self, size: usize, view: &str) -> Option<f64> {
        let pixels = if self.direction.is_none() && view == "quad" {
            size / 2
        } else {
            size
        };
        self.span.map(|span| span / pixels as f64)
    }
    pub(crate) fn capping(&self, name: &str) -> bool {
        self.clip.as_ref().is_some_and(|c| c.cap && c.applies(name))
    }
    /// Resolve against the actual selected leaves, not a generated-name prefix.
    /// Only the PNG copy is expanded. Keep array membership from the solver.
    pub(crate) fn select<S>(
        &mut self,
        items: &mut Vec<StyledShape<'_, S>>,
        assembly: Option<&crate::assembly::Assembly>,
        definition: impl Fn(&str) -> Option<String>,
    ) -> Result<Vec<String>> {
        let clip_objects = self.clip.as_ref().and_then(|c| c.objects.as_ref());
        let mut missing = self
            .hide
            .iter()
            .chain(&self.isolate)
            .chain(&self.ghost)
            .chain(self.colors.keys())
            .chain(self.offsets.keys())
            .chain(clip_objects.into_iter().flatten())
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        if missing.is_empty() {
            return Ok(vec![]);
        }
        // An explicit occurrence/group spelling must never inadvertently select
        // a same-named child definition of another imported subproject.
        let paths = crate::assets::selected_paths(items.iter().map(|i| i.name));
        let arrays = assembly
            .into_iter()
            .flat_map(|a| &a.arrays)
            .flat_map(|(root, members)| members.iter().map(move |n| (n.as_str(), root.as_str())))
            .collect::<BTreeMap<_, _>>();
        let mut colors = BTreeMap::new();
        let mut offsets = BTreeMap::new();
        let mut ghosts = BTreeSet::new();
        let mut clipped = BTreeSet::new();
        items.retain(|item| {
            let name = item.name;
            let root = name.split('/').next().unwrap();
            let mut visible = self.isolate.is_empty();
            let mut hidden = false;
            let mut apply = |key: &str| {
                missing.remove(key);
                visible |= self.isolate.contains(key);
                hidden |= self.hide.contains(key);
                if self.ghost.contains(key) {
                    ghosts.insert(name.to_owned());
                }
                if let Some(&v) = self.colors.get(key) {
                    colors.insert(name.to_owned(), v);
                }
                if let Some(&v) = self.offsets.get(key) {
                    offsets.insert(name.to_owned(), v);
                }
                if clip_objects.is_some_and(|s| s.contains(key)) {
                    clipped.insert(name.to_owned());
                }
            };
            // Last match wins: definition, array, outer to inner group, leaf.
            let mut def = |id: &str| {
                if !paths.contains(id) && !assembly.is_some_and(|a| a.arrays.contains_key(id)) {
                    apply(id);
                }
                apply(&format!("def:{id}"));
            };
            if let Some(instance) = assembly.and_then(|a| a.instances.get(root)) {
                def(&instance.definition);
            }
            if let Some(id) = definition(name) {
                def(&id);
            }
            if let Some(array) = arrays.get(root) {
                apply(array);
            }
            for (i, _) in name.match_indices('/') {
                apply(&name[..i]);
            }
            apply(name);
            visible && !hidden
        });
        if !self.ignore_unknown
            && let Some(name) = missing.first()
        {
            return Err(invalid(format!(
                "unknown preview object in selection: {name}"
            )));
        }
        if items.is_empty() {
            return Err(invalid("preview hides every selected object"));
        }
        let warnings = missing
            .into_iter()
            .map(|name| format!("ignored unknown preview object: {name}"))
            .collect();
        if let Some(c) = &mut self.clip
            && c.objects.is_some()
        {
            c.objects = Some(clipped);
        }
        self.colors = colors;
        self.ghost = ghosts;
        self.offsets = offsets;
        Ok(warnings)
    }
}
fn error(e: impl ToString) -> Error {
    Error::new("E_EXPORT", e.to_string())
}

impl<K: Kernel> Engine<K> {
    pub(super) fn render_png(
        &self,
        path: &Path,
        mut items: Vec<StyledShape<'_, K::Shape>>,
        view: &str,
        size: usize,
        preview: &Preview,
        mesh_ms: Option<&mut f64>,
    ) -> Result<MeshQuality> {
        preview.validate(view)?;
        if preview.explode.is_some_and(|v| !(0.0..=1e9).contains(&v)) {
            return Err(invalid("explode must be a nonnegative distance in mm"));
        }
        let mut preview = preview.clone();
        let warnings = preview.select(&mut items, self.assembly.as_ref(), |name| {
            self.leaves.get(name).map(|v| v.definition.clone())
        })?;
        let timer = Timer::start(mesh_ms.is_some());
        let (mut meshes, mut quality) = self.meshes(&items, MeshTarget::Png)?;
        quality.warnings.extend(warnings);
        if let Some(ms) = mesh_ms {
            *ms = timer.ms();
        }
        let labels = items
            .iter()
            .map(|p| (p.name, p.rgb, self.parts[p.name].solid.summary().centroid))
            .collect::<Vec<_>>();
        preview.displace(&labels, &mut meshes);
        preview.draw(path, &labels, &meshes, view, size)?;
        Ok(quality)
    }
}
impl Preview {
    pub(crate) fn displace(&self, items: &[(&str, [u8; 3], P)], meshes: &mut [PlacedMesh]) {
        let offsets = self.displacements(items.iter().map(|p| (p.0, p.2)));
        for (mesh, p) in meshes.iter_mut().zip(items) {
            if let Some(&delta) = offsets.get(p.0) {
                let pose = mesh.pose;
                mesh.pose = Frame::new(along(pose.origin(), delta, 1.), pose.u(), pose.v())
                    .expect("finite display offset");
            }
        }
    }
    pub(crate) fn draw(
        &self,
        path: &Path,
        items: &[(&str, [u8; 3], P)],
        meshes: &[PlacedMesh],
        view: &str,
        size: usize,
    ) -> Result<()> {
        let preview = self;
        let budget = fanshape_lang::ResourceBudget::current();
        let mut layers = meshes
            .iter()
            .zip(items)
            .map(|(mesh, p)| {
                (
                    mesh.local.triangles.as_slice(),
                    preview.colors.get(p.0).copied().unwrap_or(p.1),
                )
            })
            .collect::<Vec<_>>();
        let mut display = Display {
            background: preview.background,
            hide_labels: preview.labels == Some(false),
            poses: meshes.iter().map(|m| m.pose).collect(),
            normals: meshes.iter().map(|m| m.local.normals.as_slice()).collect(),
            camera: preview.camera()?,
            framing: preview.center.zip(preview.span),
            clip: preview
                .clip
                .as_ref()
                .and_then(|plane| unit(plane.normal).map(|n| (n, plane.offset))),
            markers: &preview.markers,
            ghost: items.iter().map(|p| preview.ghost.contains(p.0)).collect(),
            ..Default::default()
        };
        let mut caps = Vec::new();
        if let Some(plane) = &self.clip {
            if plane.objects.is_some() || plane.cap {
                display.clip_mask = items.iter().map(|p| plane.applies(p.0)).collect();
            }
            if plane.cap {
                let (n, d) = display.clip.ok_or_else(|| invalid("invalid cap plane"))?;
                let mut left = budget.bytes() / 16 / std::mem::size_of::<Triangle>();
                for (i, mesh) in meshes.iter().enumerate() {
                    if !display.clip_mask[i] {
                        continue;
                    }
                    let cap = section::cap(
                        mesh.local
                            .triangles
                            .iter()
                            .map(|t| t.map(|p| mesh.pose.transform(p))),
                        n,
                        d,
                        &mut left,
                    )
                    .map_err(|e| {
                        error(format!(
                            "clip.cap for {}: {e}; adjust the plane or omit the cap",
                            items[i].0
                        ))
                    })?;
                    if !cap.is_empty() {
                        caps.push((cap, i));
                    }
                }
                display.cap_start = Some(layers.len());
                display.hatch = plane.hatch;
                for (triangles, i) in &caps {
                    // World-space layers without a placement or interpolated normals.
                    layers.push((triangles, plane.fill.unwrap_or(layers[*i].1)));
                    display.ghost.push(display.ghost[*i]);
                    display.clip_mask.push(false);
                }
            }
        }
        let side = if view == "quad" && !self.custom_camera() {
            size.div_ceil(2)
        } else {
            size
        };
        let planes = if display.ghost.contains(&true) { 2 } else { 1 };
        budget.check(
            "preview",
            "sample buffers",
            side * side * 4 * (20 * planes + 2),
            budget.bytes() / 2,
        )?;
        budget.check(
            "preview",
            "occurrence index",
            layers.len().saturating_mul(1088),
            budget.bytes() / 8,
        )?;
        fanshape_render::png_display_bounded(
            path,
            &layers,
            view,
            size,
            &display,
            budget.bytes() / 8,
        )
        .map_err(error)
    }
}
impl<K: Kernel> Engine<K> {
    pub(super) fn write_scene(
        &self,
        path: &Path,
        items: &[StyledShape<'_, K::Shape>],
        mesh_ms: Option<&mut f64>,
    ) -> Result<MeshQuality> {
        #[derive(Serialize)]
        struct Object<'a> {
            name: &'a str,
            definition: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            parent: Option<&'a str>,
            object_to_world: Frame,
            color_rgb: [u8; 3],
            summary: &'a ShapeSummary,
            triangles: &'a [Triangle],
            #[serde(skip_serializing_if = "<[CornerNormals]>::is_empty")]
            normals: &'a [CornerNormals],
        }
        let nested = items.iter().any(|p| p.name.contains('/'));
        let version = if nested { 2 } else { 1 };
        let selected = crate::assets::selected_paths(items.iter().map(|item| item.name));
        let relationships = json!(
            self.relationships()
                .into_iter()
                .filter(|r| r["endpoints"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|e| selected.contains(e.as_str().unwrap())))
                .collect::<Vec<_>>()
        );
        let timer = Timer::start(mesh_ms.is_some());
        let (meshes, quality) = self.meshes(items, MeshTarget::Scene)?;
        if let Some(ms) = mesh_ms {
            *ms = timer.ms();
        }
        let mut writer = BufWriter::new(File::create(path).map_err(error)?);
        write!(writer,"{{\"schema\":\"fanshape.render_scene.v{version}\",\"units\":\"mm\",\"handedness\":\"right\",\"up\":\"z\",\"geometry_space\":\"world\",\"mesh_tolerance_mm\":{MESH_TOL},\"relationships\":{relationships},").map_err(error)?;
        if nested {
            let mut groups = self.group_poses();
            groups.retain(|name, _| selected.contains(name.as_str()));
            write!(writer, "\"groups_to_world\":{},", json!(groups)).map_err(error)?;
        }
        write!(writer, "\"objects\":[").map_err(error)?;
        // Serialize one occurrence at a time; no full scene JSON tree or mesh IPC.
        for (i, (p, mesh)) in items.iter().zip(meshes).enumerate() {
            let leaf = &self.leaves[p.name];
            let mesh = mesh.world();
            let object = Object {
                name: p.name,
                definition: &leaf.definition,
                parent: nested.then(|| {
                    p.name
                        .rsplit_once('/')
                        .map_or("world", |(parent, _)| parent)
                }),
                object_to_world: leaf.pose,
                color_rgb: p.rgb,
                summary: self.parts[p.name].solid.summary(),
                triangles: &mesh.triangles,
                normals: &mesh.normals,
            };
            if i > 0 {
                writer.write_all(b",").map_err(error)?;
            }
            serde_json::to_writer(&mut writer, &object).map_err(error)?;
        }
        writer.write_all(b"]}\n").map_err(error)?;
        writer.flush().map_err(error)?;
        Ok(quality)
    }
}

impl Preview {
    fn displacements<'a>(&self, points: impl Iterator<Item = (&'a str, P)>) -> BTreeMap<String, P> {
        let points = points.collect::<Vec<_>>();
        let mut centers: BTreeMap<&str, (P, usize)> = BTreeMap::new();
        for &(name, point) in &points {
            for n in std::iter::once("")
                .chain(name.match_indices('/').map(|(i, _)| &name[..i]))
                .chain(std::iter::once(name))
            {
                let (sum, count) = centers.entry(n).or_default();
                *sum = along(*sum, point, 1.);
                *count += 1;
            }
        }
        let center = |n: &str| {
            let (sum, count) = centers[n];
            sum.map(|v| v / count as f64)
        };
        points
            .into_iter()
            .enumerate()
            .map(|(i, (name, _))| {
                let mut delta = [0.; 3];
                let mut parent = "";
                for child in name
                    .match_indices('/')
                    .map(|(j, _)| &name[..j])
                    .chain(std::iter::once(name))
                {
                    if let Some(mm) = self.explode
                        && centers[parent].1 > centers[child].1
                    {
                        let angle = std::f64::consts::TAU * i as f64 / centers[""].1 as f64;
                        let dir = unit(along(center(child), center(parent), -1.)).unwrap_or([
                            angle.cos(),
                            angle.sin(),
                            0.,
                        ]);
                        delta = along(delta, dir, mm);
                    }
                    if let Some(offset) = self.offsets.get(child) {
                        delta = along(delta, *offset, 1.)
                    }
                    parent = child;
                }
                (name.to_owned(), delta)
            })
            .collect()
    }
}
