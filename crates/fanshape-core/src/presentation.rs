//! Display overrides apply to independent PNG meshes only. The renderer handoff
//! uses unmodified world triangles, including when both are written together.
use crate::{Engine, Kernel, MESH_TOL, Timer};
use fanshape_kernel::{
    Point3 as P, ShapeSummary, StyledShape, Triangle,
    geometry::{Frame, along, cross, norm, unit},
};
use fanshape_lang::{Error, Result, invalid};
use fanshape_render::Display;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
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
    fn visible(&self, name: &str) -> bool {
        !self.hide.contains(name) && (self.isolate.is_empty() || self.isolate.contains(name))
    }
    fn select<S>(&self, items: &mut Vec<StyledShape<'_, S>>) -> Result<()> {
        let names = items.iter().map(|i| i.name).collect::<BTreeSet<_>>();
        for name in self
            .hide
            .iter()
            .chain(&self.isolate)
            .chain(&self.ghost)
            .chain(self.colors.keys())
            .chain(self.offsets.keys())
        {
            if !names.contains(name.as_str()) {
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
    ) -> Result<()> {
        preview.validate(view)?;
        preview.select(&mut items)?;
        let timer = Timer::start(mesh_ms.is_some());
        let mut meshes = items
            .iter()
            .map(|p| self.kernel.mesh(p.shape, MESH_TOL))
            .collect::<fanshape_kernel::Result<Vec<_>>>()
            .map_err(|e| error(e.message))?;
        if let Some(ms) = mesh_ms {
            *ms = timer.ms();
        }
        for (mesh, p) in meshes.iter_mut().zip(&items) {
            if let Some(&delta) = preview.offsets.get(p.name) {
                for point in mesh.iter_mut().flatten() {
                    *point = along(*point, delta, 1.);
                }
            }
        }
        let layers = meshes
            .iter()
            .zip(&items)
            .map(|(mesh, p)| {
                (
                    mesh.as_slice(),
                    preview.colors.get(p.name).copied().unwrap_or(p.rgb),
                )
            })
            .collect::<Vec<_>>();
        let display = Display {
            camera: preview.camera()?,
            framing: preview.center.zip(preview.span),
            clip: preview
                .clip
                .as_ref()
                .and_then(|plane| unit(plane.normal).map(|n| (n, plane.offset))),
            markers: &preview.markers,
            ghost: items
                .iter()
                .map(|p| preview.ghost.contains(p.name))
                .collect(),
        };
        fanshape_render::png_display(path, &layers, view, size, &display).map_err(error)
    }

    pub(super) fn write_scene(
        &self,
        path: &Path,
        items: &[StyledShape<'_, K::Shape>],
        part: Option<&str>,
        mut mesh_ms: Option<&mut f64>,
    ) -> Result<()> {
        #[derive(Serialize)]
        struct Object<'a> {
            name: &'a str,
            definition: &'a str,
            object_to_world: Frame,
            color_rgb: [u8; 3],
            summary: &'a ShapeSummary,
            triangles: &'a [Triangle],
        }
        let identity = Frame::new([0.; 3], [1., 0., 0.], [0., 1., 0.]).expect("identity frame");
        let mut relationships = self
            .assembly
            .as_ref()
            .map_or_else(|| json!([]), |s| s.relationships(part));
        // A focused export must not contain dangling relation endpoints.
        if let Some(name) = part
            && let Json::Array(rows) = &mut relationships
        {
            rows.retain(|r| {
                r["endpoints"]
                    .as_array()
                    .is_some_and(|ends| ends.iter().all(|e| e == name))
            });
        }
        let mut writer = BufWriter::new(File::create(path).map_err(error)?);
        write!(writer,"{{\"schema\":\"fanshape.render_scene.v1\",\"units\":\"mm\",\"handedness\":\"right\",\"up\":\"z\",\"geometry_space\":\"world\",\"mesh_tolerance_mm\":{MESH_TOL},\"relationships\":{relationships},\"objects\":[").map_err(error)?;
        // Serialize one occurrence at a time; no full scene JSON tree or mesh IPC.
        let mut count = 0;
        for (i, p) in items.iter().enumerate() {
            let timer = Timer::start(mesh_ms.is_some());
            let triangles = self
                .kernel
                .mesh(p.shape, MESH_TOL)
                .map_err(|e| error(e.message))?;
            if let Some(ms) = mesh_ms.as_deref_mut() {
                *ms += timer.ms();
            }
            count += triangles.len();
            if count > 1_000_000 {
                return Err(Error::new("E_BUDGET", "scene limit: 1000000 triangles"));
            }
            if triangles.is_empty() || triangles.iter().flatten().flatten().any(|v| !v.is_finite())
            {
                return Err(error("invalid scene mesh"));
            }
            let instance = self.assembly.as_ref().and_then(|a| a.instances.get(p.name));
            let object = Object {
                name: p.name,
                definition: instance.map_or(p.name, |inst| inst.definition.as_str()),
                object_to_world: instance.map_or(identity, |inst| inst.pose),
                color_rgb: p.rgb,
                summary: self.parts[p.name].solid.summary(),
                triangles: &triangles,
            };
            if i > 0 {
                writer.write_all(b",").map_err(error)?;
            }
            serde_json::to_writer(&mut writer, &object).map_err(error)?;
        }
        writer.write_all(b"]}\n").map_err(error)?;
        writer.flush().map_err(error)
    }
}
