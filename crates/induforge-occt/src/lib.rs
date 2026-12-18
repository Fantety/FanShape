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
}
impl Reply {
    fn new() -> Self {
        Self {
            shape: null_mut(),
            data: null_mut(),
            count: 0,
            error: [0; 1024],
        }
    }
}
type Invoke = unsafe extern "C" fn(
    *mut Reply,
    *const c_char,
    *const *mut c_void,
    usize,
    *const f64,
    usize,
    *const c_char,
    u32,
);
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
        let f = GetProcAddress(h, c"forge_v1".as_ptr().cast()).ok_or("bridge ABI mismatch")?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Invoke,
        >(f))
    }
}
struct Raw {
    ptr: *mut c_void,
    session: Rc<Invoke>,
}
impl Drop for Raw {
    fn drop(&mut self) {
        unsafe {
            (self.session.as_ref())(
                &mut Reply::new(),
                c"drop_shape".as_ptr(),
                &self.ptr,
                1,
                null(),
                0,
                null(),
                0,
            )
        }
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
        let op = CString::new(name).unwrap();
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
            (self.0)(
                &mut r,
                op.as_ptr(),
                shapes.as_ptr(),
                shapes.len(),
                v.as_ptr(),
                v.len(),
                file.as_ptr(),
                feature,
            );
            if r.error[0] != 0 {
                return Err(CStr::from_ptr(r.error.as_ptr())
                    .to_string_lossy()
                    .into_owned());
            }
            if !r.data.is_null() {
                data = std::slice::from_raw_parts(r.data, r.count).to_vec();
                (self.0)(
                    &mut Reply::new(),
                    c"drop_data".as_ptr(),
                    null(),
                    0,
                    r.data,
                    r.count,
                    null(),
                    0,
                );
            }
        }
        let s = (!r.shape.is_null()).then(|| {
            Shape(Rc::new(Raw {
                ptr: r.shape,
                session: self.0.clone(),
            }))
        });
        Ok((s, data))
    }
    fn data(&self, name: &str, input: &[&Shape], v: &[f64]) -> Result<Vec<f64>> {
        let data = self.call(name, input, v, None, 0)?.1;
        let valid = match name {
            "summary" => data.len() == 14,
            "distance" => data.len() == 1,
            "section" | "footprint" => data.len() == 2,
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
            Op::Box(v) => ("box", v.to_vec()),
            Op::Cylinder(r, h) => ("cyl", vec![*r, *h]),
            Op::Cone(a, b, h) => ("cone", vec![*a, *b, *h]),
            Op::Sphere(r) => ("sphere", vec![*r]),
            Op::Torus(a, b) => ("torus", vec![*a, *b]),
            Op::Circle(r) => ("circle", vec![*r]),
            Op::Profile(p, segs) => {
                let mut v = p.to_vec();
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
                ("profile", v)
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
        let d = self.data("summary", &[s], &[deep as u8 as f64])?;
        Ok(ShapeSummary {
            solids: d[0] as _,
            volume: d[1],
            area: d[2],
            bbox: [point(&d[3..]), point(&d[6..])],
            size: std::array::from_fn(|i| d[i + 6] - d[i + 3]),
            centroid: point(&d[9..]),
            faces: d[12] as _,
            edges: d[13] as _,
        })
    }
    fn edges(&self, s: &Shape) -> Result<Vec<Edge>> {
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
            })
            .collect())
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
