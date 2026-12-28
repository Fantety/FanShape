//! Display overrides apply to independent PNG meshes only. The renderer handoff
//! uses unmodified world triangles, including when both are written together.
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
    markers: Vec<P>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plane {
    normal: P,
    offset: f64,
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
    pub(crate) fn visible(&self, name: &str) -> bool {
        !self.hide.iter().any(|n| crate::assets::matches(name, n))
            && (self.isolate.is_empty()
                || self.isolate.iter().any(|n| crate::assets::matches(name, n)))
    }
    pub(crate) fn select<S>(&self, items: &mut Vec<StyledShape<'_, S>>) -> Result<()> {
        let names = items.iter().map(|i| i.name).collect::<BTreeSet<_>>();
        for name in self
            .hide
            .iter()
            .chain(&self.isolate)
            .chain(&self.ghost)
            .chain(self.colors.keys())
            .chain(self.offsets.keys())
        {
            if !names.iter().any(|n| crate::assets::matches(n, name)) {
                return Err(invalid(format!(
                    "unknown preview object in selection: {name}"
                )));
            }
        }
        items.retain(|p| self.visible(p.name));
        if items.is_empty() {
            return Err(invalid("preview hides every selected object"));
        }
        Ok(())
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
        preview.select(&mut items)?;
        let timer = Timer::start(mesh_ms.is_some());
        let (mut meshes, quality) = self.meshes(&items, MeshTarget::Png)?;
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
        let layers = meshes
            .iter()
            .zip(items)
            .map(|(mesh, p)| {
                (
                    mesh.local.triangles.as_slice(),
                    preview
                        .colors
                        .iter()
                        .filter(|(n, _)| crate::assets::matches(p.0, n))
                        .max_by_key(|(n, _)| n.len())
                        .map(|(_, c)| *c)
                        .unwrap_or(p.1),
                )
            })
            .collect::<Vec<_>>();
        let display = Display {
            poses: meshes.iter().map(|m| m.pose).collect(),
            normals: meshes.iter().map(|m| m.local.normals.as_slice()).collect(),
            camera: preview.camera()?,
            framing: preview.center.zip(preview.span),
            clip: preview
                .clip
                .as_ref()
                .and_then(|plane| unit(plane.normal).map(|n| (n, plane.offset))),
            markers: &preview.markers,
            ghost: items
                .iter()
                .map(|p| preview.ghost.iter().any(|n| crate::assets::matches(p.0, n)))
                .collect(),
        };
        let budget = fanshape_lang::ResourceBudget::current();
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
