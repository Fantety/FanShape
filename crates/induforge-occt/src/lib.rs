//! The only unsafe code in the geometry adapter is the narrow bridge below.
use induforge_kernel::*;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
    rc::Rc,
    sync::OnceLock,
};
use windows_sys::Win32::System::LibraryLoader::*;
#[repr(C)]
struct Reply {
    shape: *mut c_void,
    data: *mut f64,
    count: usize,
    error: [c_char; 1024],
    kind: u32,
    status: u32,
    warning: [c_char; 1024],
}
impl Reply {
    fn new() -> Self {
        Self {
            shape: null_mut(),
            data: null_mut(),
            count: 0,
            error: [0; 1024],
            kind: 0,
            status: 0,
            warning: [0; 1024],
        }
    }
}
#[repr(C)]
struct RequestV2 {
    version: u32,
    size: u32,
    op: u32,
    tag: u32,
    input: *const *mut c_void,
    n: usize,
    values: *const f64,
    count: usize,
    path: *const c_char,
    tolerance: TolerancePolicy,
}
impl RequestV2 {
    fn new(op: u32) -> Self {
        Self {
            version: 2,
            size: std::mem::size_of::<Self>() as u32,
            op,
            tag: 0,
            input: null(),
            n: 0,
            values: null(),
            count: 0,
            path: null(),
            tolerance: TOL,
        }
    }
}
type Invoke = unsafe extern "C" fn(*mut Reply, *const RequestV2);
include!(concat!(env!("OUT_DIR"), "/operations.rs"));
fn load() -> Result<Invoke> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().unwrap();
    let dir = if dir.ends_with("deps") && !dir.join("runtime").is_dir() {
        dir.parent().unwrap()
    } else {
        dir
    };
    let path = dir.join("runtime").join("bin").join("forge_occt.dll");
    let utf16: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // Absolute path, no CWD or PATH DLL lookup. Module stays resident until process exit.
    unsafe {
        let h = LoadLibraryExW(
            utf16.as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if h.is_null() {
            return Err(format!(
                "{}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        let f = GetProcAddress(h, c"forge_v2".as_ptr().cast()).ok_or("bridge ABI mismatch")?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Invoke,
        >(f))
    }
}
struct Raw {
    ptr: *mut c_void,
    session: Rc<Invoke>,
    warnings: Vec<String>,
}
impl Drop for Raw {
    fn drop(&mut self) {
        let req = RequestV2 {
            input: &self.ptr,
            n: 1,
            ..RequestV2::new(0)
        };
        // SAFETY: Rc owns the last live reference to this DLL allocation.
        unsafe { (self.session.as_ref())(&mut Reply::new(), &req) }
    }
}
#[derive(Clone)]
pub struct Shape(Rc<Raw>);
pub struct OcctKernel(Rc<Invoke>);
impl OcctKernel {
    pub fn new() -> Result<Self> {
        static API: OnceLock<Result<Invoke>> = OnceLock::new();
        Ok(Self(Rc::new(API.get_or_init(load).clone()?)))
    }
    fn call(
        &self,
        name: &str,
        input: &[&Shape],
        v: &[f64],
        path: Option<&Path>,
        feature: u32,
    ) -> Result<(Option<Shape>, Vec<f64>)> {
        if input.iter().any(|s| !Rc::ptr_eq(&self.0, &s.0.session)) {
            return Err("foreign session handle".into());
        }
        if v.iter().any(|x| !x.is_finite()) {
            return Err("non-finite geometry".into());
        }
        let op = OPERATIONS
            .iter()
            .position(|n| *n == name)
            .ok_or("unknown operation")? as u32;
        let shapes: Vec<_> = input.iter().map(|s| s.0.ptr).collect();
        let file = CString::new(
            path.unwrap_or(Path::new(""))
                .to_str()
                .ok_or("non UTF-8 path")?,
        )
        .map_err(|e| e.to_string())?;
        let mut r = Reply::new();
        let mut data = vec![];
        // All inputs live through the synchronous call. Copy returned buffers before releasing
        // them via their allocating DLL; shape references retain the allocator and session ID.
        unsafe {
            let req = RequestV2 {
                input: shapes.as_ptr(),
                n: shapes.len(),
                values: v.as_ptr(),
                count: v.len(),
                path: file.as_ptr(),
                tag: feature,
                ..RequestV2::new(op)
            };
            (self.0)(&mut r, &req);
            if r.status != 0 {
                let message = CStr::from_ptr(r.error.as_ptr()).to_string_lossy();
                let category = match r.status {
                    2 => "measurement",
                    3 => "topology",
                    4 => "boolean",
                    5 => "feature",
                    _ => "kernel",
                };
                let detail = message
                    .strip_prefix(category)
                    .and_then(|s| s.strip_prefix(": "))
                    .unwrap_or(&message);
                return Err(format!("{category}: {detail} ({name})"));
            }
            if !r.data.is_null() {
                data = std::slice::from_raw_parts(r.data, r.count).to_vec();
                (self.0)(
                    &mut Reply::new(),
                    &RequestV2 {
                        values: r.data,
                        count: r.count,
                        ..RequestV2::new(1)
                    },
                );
            }
        }
        let s = (!r.shape.is_null()).then(|| {
            let mut warnings: Vec<_> = input
                .iter()
                .flat_map(|s| s.0.warnings.iter().cloned())
                .collect();
            if r.warning[0] != 0 {
                // The bridge always terminates the fixed-size warning buffer.
                let text = unsafe { CStr::from_ptr(r.warning.as_ptr()) }.to_string_lossy();
                warnings.extend(text.lines().map(|msg| format!("{name}: {msg}")));
            }
            warnings.sort();
            warnings.dedup();
            Shape(Rc::new(Raw {
                ptr: r.shape,
                session: self.0.clone(),
                warnings,
            }))
        });
        if r.kind
            != (if s.is_some() {
                1
            } else if data.is_empty() {
                0
            } else {
                2
            })
        {
            return Err("invalid result kind".into());
        }
        Ok((s, data))
    }
    fn data(&self, name: &str, input: &[&Shape], v: &[f64]) -> Result<Vec<f64>> {
        let data = self.call(name, input, v, None, 0)?.1;
        let valid = match name {
            "summary" => data.len() == 17,
            "history" => data.len().is_multiple_of(2),
            "distance" => data.len() == 1,
            "section" | "footprint" | "overlap" => data.len() == 2,
            "nesting" => data.len() == input.len() * 2,
            "faces" => data.len().is_multiple_of(11),
            "edges" => data.len().is_multiple_of(16),
            "mesh" => !data.is_empty() && data.len().is_multiple_of(9),
            _ => false,
        };
        if !valid || data.iter().any(|x| !x.is_finite()) {
            return Err(format!("invalid {name} response from geometry bridge"));
        }
        Ok(data)
    }
}
impl Kernel for OcctKernel {
    type Shape = Shape;
    fn make(&self, op: &Op, input: &[&Shape], feature: u32) -> Result<Shape> {
        let (name, v) = match op {
            Op::Member(i) => ("member", vec![*i as f64]),
            Op::Box(v) => ("box", v.to_vec()),
            Op::Cylinder(r, h) => ("cyl", vec![*r, *h]),
            Op::Cone(a, b, h) => ("cone", vec![*a, *b, *h]),
            Op::Sphere(r) => ("sphere", vec![*r]),
            Op::Torus(a, b) => ("torus", vec![*a, *b]),
            Op::Circle(r) => ("circle", vec![*r]),
            Op::Perforate => ("perforate", vec![]),
            Op::Loft { ruled } => ("loft", vec![*ruled as u8 as f64]),
            Op::Profile(p, segs)
            | Op::Sweep {
                start: p,
                segments: segs,
                ..
            } => {
                let (name, mut v) = if let Op::Sweep { xdir, .. } = op {
                    ("sweep", xdir.unwrap_or_default().to_vec())
                } else {
                    ("profile", vec![])
                };
                v.extend(p);
                for seg in segs {
                    match seg {
                        Segment::Line(p) => {
                            v.push(0.);
                            v.extend(p)
                        }
                        Segment::Arc(m, p) => {
                            v.push(1.);
                            v.extend(m);
                            v.extend(p)
                        }
                    }
                }
                (name, v)
            }
            Op::Extrude(v) => ("extrude", v.to_vec()),
            Op::Move(v) => ("move", v.to_vec()),
            Op::Mirror(v) => ("mirror", v.to_vec()),
            Op::Rotate(a, d) | Op::Revolve(a, d) => {
                let mut v = a.to_vec();
                v.push(d.to_radians());
                (
                    if matches!(op, Op::Rotate(..)) {
                        "rotate"
                    } else {
                        "revolve"
                    },
                    v,
                )
            }
            Op::Boolean(b) => (
                match b {
                    Boolean::Cut => "cut",
                    Boolean::Add => "add",
                    Boolean::Intersect => "intersect",
                },
                vec![],
            ),
            Op::Compound => ("compound", vec![]),
            Op::Fillet(d, ids) | Op::Chamfer(d, ids) => {
                let mut v = vec![*d];
                v.extend(ids.iter().map(|i| *i as f64));
                (
                    if matches!(op, Op::Fillet(..)) {
                        "fillet"
                    } else {
                        "chamfer"
                    },
                    v,
                )
            }
        };
        self.call(name, input, &v, None, feature)?
            .0
            .ok_or_else(|| format!("{name} returned no shape"))
    }
    fn analyze(&self, s: &Shape, deep: bool) -> Result<ShapeSummary> {
        self.measure(s, deep).map(|r| r.0)
    }
    fn measure(&self, s: &Shape, deep: bool) -> Result<(ShapeSummary, MeasurementReport)> {
        let d = self.data("summary", &[s], &[deep as u8 as f64])?;
        Ok((
            ShapeSummary {
                solids: d[0] as _,
                volume: d[1],
                area: d[2],
                bbox: [point(&d[3..]), point(&d[6..])],
                size: std::array::from_fn(|i| d[i + 6] - d[i + 3]),
                centroid: point(&d[9..]),
                faces: d[12] as _,
                edges: d[13] as _,
            },
            MeasurementReport {
                volume_error: d[14],
                area_error: d[15],
                refinement_order: d[16] as u32,
            },
        ))
    }
    fn warnings(&self, s: &Shape) -> Vec<String> {
        s.0.warnings.clone()
    }
    fn verify_cut(&self, result: &Shape, tool: &Shape, planes: &[Plane]) -> Result<()> {
        let mut args = Vec::new();
        for p in planes {
            args.extend(p.point);
            args.extend(p.normal);
        }
        self.call("verify_cut", &[result, tool], &args, None, 0)
            .map(|_| ())
    }
    fn history(&self, s: &Shape) -> Result<TopologyHistory> {
        let mut h = TopologyHistory::default();
        for pair in self.data("history", &[s], &[])?.as_chunks::<2>().0 {
            let (edge, tag) = (pair[0] as u32, pair[1] as u32);
            if edge == 0 {
                h.deleted.push(tag)
            } else {
                h.origins.entry(edge).or_default().push(tag)
            }
        }
        Ok(h)
    }
    fn nesting(&self, contours: &[&Shape]) -> Result<Vec<Nesting>> {
        let d = self.data("nesting", contours, &[])?;
        let mut out = Vec::with_capacity(contours.len());
        for &[parent, depth] in d.as_chunks::<2>().0 {
            if parent.fract() != 0.
                || depth.fract() != 0.
                || !(-1. ..contours.len() as f64).contains(&parent)
                || !(0. ..contours.len() as f64).contains(&depth)
            {
                return Err("invalid contour nesting index".into());
            }
            out.push(Nesting {
                parent: (parent >= 0.).then_some(parent as usize),
                depth: depth as usize,
            });
        }
        if out
            .iter()
            .any(|n| n.depth != n.parent.map_or(0, |i| out[i].depth + 1))
        {
            return Err("invalid contour nesting depth".into());
        }
        Ok(out)
    }
    fn faces(&self, s: &Shape) -> Result<Vec<Face>> {
        self.data("faces", &[s], &[])?
            .as_chunks::<11>()
            .0
            .iter()
            .enumerate()
            .map(|(i, d)| {
                if d[0] != (i + 1) as f64
                    || d[2] <= 0.
                    || d[9] < 0.
                    || d[10].fract() != 0.
                    || !(0. ..=u32::MAX as f64).contains(&d[10])
                {
                    return Err("invalid face data".into());
                }
                Ok(Face {
                    id: d[0] as _,
                    kind: match d[1] {
                        0. => SurfaceKind::Other,
                        1. => SurfaceKind::Plane,
                        2. => SurfaceKind::Cylinder,
                        3. => SurfaceKind::Cone,
                        4. => SurfaceKind::Sphere,
                        5. => SurfaceKind::Torus,
                        _ => return Err("invalid surface type".into()),
                    },
                    area: d[2],
                    centroid: point(&d[3..]),
                    axis: point(&d[6..]),
                    radius: d[9],
                    wires: d[10] as _,
                })
            })
            .collect()
    }
    fn edges(&self, s: &Shape) -> Result<Vec<Edge>> {
        let history = self.history(s)?;
        Ok(self
            .data("edges", &[s], &[])?
            .as_chunks::<16>()
            .0
            .iter()
            .map(|d| Edge {
                id: d[0] as _,
                kind: match d[1] as u8 {
                    1 => GeometryKind::Line,
                    2 => GeometryKind::Circle,
                    _ => GeometryKind::Other,
                },
                length: d[2],
                radius: d[3],
                axis: point(&d[4..]),
                center: point(&d[7..]),
                rim: d[10] as _,
                planar: d[11] as i32 & 1 != 0,
                cylindrical: d[11] as i32 & 2 != 0,
                normal: point(&d[12..]),
                planar_axes: std::array::from_fn(|i| (d[11] as u32) & (4 << i) != 0),
                origin: d[15] as _,
                origins: history
                    .origins
                    .get(&(d[0] as u32))
                    .cloned()
                    .unwrap_or_default(),
            })
            .collect())
    }
    fn overlap(&self, a: &Shape, b: &Shape) -> Result<(f64, f64)> {
        let d = self.data("overlap", &[a, b], &[])?;
        if d[0] < 0. || d[1] < 0. || d[1] > TOL.volume + TOL.relative * d[0] {
            return Err("measurement: invalid common volume or integration error".into());
        }
        Ok((d[0], d[1]))
    }
    fn distance(&self, a: &Shape, b: &Shape) -> Result<f64> {
        Ok(self.data("distance", &[a, b], &[])?[0])
    }
    fn section(&self, s: &Shape, p: Point3, n: Vector3) -> Result<(usize, f64)> {
        let d = self.data("section", &[s], &[p, n].concat())?;
        Ok((d[0] as _, d[1]))
    }
    fn footprint(&self, tool: &Shape, stock: &Shape, plane: Plane) -> Result<(f64, f64)> {
        let d = self.data(
            "footprint",
            &[tool, stock],
            &[plane.point, plane.normal].concat(),
        )?;
        Ok((d[0], d[1]))
    }
    fn mesh(&self, s: &Shape, t: f64) -> Result<TriangleMesh> {
        Ok(self
            .data("mesh", &[s], &[t])?
            .as_chunks::<9>()
            .0
            .iter()
            .map(|d| [point(d), point(&d[3..]), point(&d[6..])])
            .collect())
    }
    fn write(&self, s: &Shape, path: &Path, format: Format) -> Result<()> {
        self.call(
            match format {
                Format::Step => "step",
                Format::Brep => "brep",
            },
            &[s],
            &[],
            Some(path),
            0,
        )?;
        Ok(())
    }
    fn read(&self, path: &Path, format: Format) -> Result<Shape> {
        self.call(
            match format {
                Format::Step => "read_step",
                Format::Brep => "read_brep",
            },
            &[],
            &[],
            Some(path),
            0,
        )?
        .0
        .ok_or("empty shape".into())
    }
}
fn point(d: &[f64]) -> Point3 {
    [d[0], d[1], d[2]]
}
