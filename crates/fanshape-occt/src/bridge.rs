//! The only unsafe code in the geometry adapter is the narrow bridge below.
use fanshape_kernel::*;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    path::Path,
    ptr::{null, null_mut},
    rc::Rc,
    sync::OnceLock,
};
#[cfg(windows)]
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
    fn new(op: Operation) -> Self {
        Self {
            version: 2,
            size: std::mem::size_of::<Self>() as u32,
            op: op as u32,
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
    // Only Cargo's hashed test executables need a fallback. A distributed CLI
    // must never search for native code in parent directories if files are missing.
    let dir = if !dir.join("runtime").is_dir() && is_cargo_test_binary(&exe) {
        crate::cargo_layout::profile_dir(dir).unwrap_or(dir)
    } else {
        dir
    };
    let bin = dir.join("runtime").join("bin");
    load_bridge(&bin.join(format!(
        "{}forge_occt{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    )))
}

fn is_cargo_test_binary(exe: &Path) -> bool {
    exe.file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit_once('-'))
        .is_some_and(|(_, hash)| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(unix)]
fn load_bridge(path: &Path) -> Result<Invoke> {
    use std::os::unix::ffi::OsStrExt;
    let file = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: the absolute path and symbol are NUL-terminated. Like the Windows
    // loader, retain the library for the entire lifetime of cached function pointers.
    unsafe {
        let handle = libc::dlopen(file.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if handle.is_null() {
            let err = libc::dlerror();
            let reason = if err.is_null() {
                "dlopen failed".into()
            } else {
                CStr::from_ptr(err).to_string_lossy()
            };
            return Err(format!("{}: {reason}", path.display()).into());
        }
        let symbol = libc::dlsym(handle, c"forge_v2".as_ptr());
        if symbol.is_null() {
            libc::dlclose(handle);
            return Err("bridge ABI mismatch".into());
        }
        Ok(std::mem::transmute::<*mut c_void, Invoke>(symbol))
    }
}

#[cfg(windows)]
fn load_bridge(path: &Path) -> Result<Invoke> {
    use std::os::windows::ffi::OsStrExt;
    let utf16: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // Absolute path, no CWD or PATH DLL lookup. Module stays resident until process exit.
    unsafe {
        let h = LoadLibraryExW(
            utf16.as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if h.is_null() {
            return Err(format!("{}: {}", path.display(), std::io::Error::last_os_error()).into());
        }
        let f = GetProcAddress(h, c"forge_v2".as_ptr().cast()).ok_or("bridge ABI mismatch")?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Invoke,
        >(f))
    }
}
struct Raw {
    measured: std::cell::OnceCell<(
        fanshape_kernel::ShapeSummary,
        fanshape_kernel::MeasurementReport,
    )>,
    ptr: *mut c_void,
    session: Rc<Invoke>,
    warnings: Vec<fanshape_kernel::WarningEvent>,
}
impl Drop for Raw {
    fn drop(&mut self) {
        let req = RequestV2 {
            input: &self.ptr,
            n: 1,
            ..RequestV2::new(Operation::DropShape)
        };
        // SAFETY: Rc owns the last live reference to this DLL allocation.
        unsafe { (self.session.as_ref())(&mut Reply::new(), &req) }
    }
}
#[derive(Clone)]
pub struct Shape(Rc<Raw>, Option<Rc<Location>>);
struct Location {
    pose: geometry::Frame,
    located: std::cell::OnceCell<Shape>,
}
impl Shape {
    pub(super) fn measurements(
        &self,
        k: &OcctKernel,
    ) -> Option<
        &std::cell::OnceCell<(
            fanshape_kernel::ShapeSummary,
            fanshape_kernel::MeasurementReport,
        )>,
    > {
        (self.1.is_none() && Rc::ptr_eq(&k.0, &self.0.session)).then_some(&self.0.measured)
    }

    // A located handle is cached only after the bridge succeeds. Each occurrence
    // has its own location identity, even at coincident poses. The base stays live.
    fn ptr(&self, k: &OcctKernel) -> Result<*mut c_void> {
        let Some(location) = &self.1 else {
            return Ok(self.0.ptr);
        };
        if location.located.get().is_none() {
            let pose = location.pose;
            let local = Shape(self.0.clone(), None);
            let shape = k.make(
                &Op::Place {
                    origin: pose.origin(),
                    u: pose.u(),
                    v: pose.v(),
                },
                &[&local],
                0,
            )?;
            let _ = location.located.set(shape);
        }
        Ok(location.located.get().unwrap().0.ptr)
    }
}
// Never transfer a DLL allocation to Rust's allocator. Large mesh responses
// can be decoded directly from this immutable buffer, including on error paths.
pub(super) struct ReplyData {
    ptr: *mut f64,
    count: usize,
    release: Invoke,
}
impl ReplyData {
    pub(super) fn as_slice(&self) -> &[f64] {
        if self.count == 0 {
            return &[];
        }
        // SAFETY: a successful reply owns a contiguous, initialized double
        // array until DropData; the returned borrow cannot outlive this owner.
        unsafe { std::slice::from_raw_parts(self.ptr, self.count) }
    }
}
impl Drop for ReplyData {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: invoked exactly once through the original allocating DLL.
            unsafe {
                (self.release)(
                    &mut Reply::new(),
                    &RequestV2 {
                        values: self.ptr,
                        count: self.count,
                        ..RequestV2::new(Operation::DropData)
                    },
                );
            }
        }
    }
}
fn reply_data(r: &Reply, name: Operation, release: Invoke) -> Result<ReplyData> {
    let data = ReplyData {
        ptr: r.data,
        count: r.count,
        release,
    };
    if r.status != 0 {
        // SAFETY: the DLL writes errors with snprintf into this fixed-size array.
        let message = unsafe { CStr::from_ptr(r.error.as_ptr()) }.to_string_lossy();
        let kind = match r.status {
            2 => KernelErrorKind::Measurement,
            3 => KernelErrorKind::Topology,
            4 => KernelErrorKind::Boolean,
            5 => KernelErrorKind::Feature,
            6 => KernelErrorKind::Budget,
            _ => KernelErrorKind::Backend,
        };
        return Err(KernelError::new(kind, format!("{message} ({name})")));
    }
    if (r.count != 0 && r.data.is_null()) || r.count > isize::MAX as usize / 8 {
        return Err("invalid response buffer".into());
    }
    Ok(data)
}

// Not a general-purpose cross-thread Shape. Only the frozen native catalog is
// borrowed, not its Rust Rc, lazy placement or measurement cells. The lifetime
// of the original Shape bounds all scoped calls, including failure/unwinding.
struct FrozenCatalog<'a> {
    ptr: *mut c_void,
    invoke: Invoke,
    owner: std::marker::PhantomData<&'a Shape>,
}
// SAFETY: the catalog is constructed once, held as shared_ptr<const Catalog>,
// and never modified after publication. The only operations exposed to workers
// use thread-local writers or copies for meshing. No Rust Rc state is touched.
unsafe impl Sync for FrozenCatalog<'_> {}
impl CatalogView for FrozenCatalog<'_> {
    fn write_binary(&self, id: u32, path: &Path) -> Result<()> {
        let file =
            CString::new(path.to_str().ok_or("non UTF-8 path")?).map_err(|e| e.to_string())?;
        let value = id as f64;
        let req = RequestV2 {
            input: &self.ptr,
            n: 1,
            values: &value,
            count: 1,
            path: file.as_ptr(),
            ..RequestV2::new(Operation::BinaryWrite)
        };
        let mut r = Reply::new();
        // SAFETY: the file name and member number outlive the synchronous
        // call. The native catalog is immutable and borrowed by this view.
        unsafe { (self.invoke)(&mut r, &req) };
        reply_data(&r, Operation::BinaryWrite, self.invoke)?;
        if r.kind != 0 {
            return Err("invalid binary writer response".into());
        }
        Ok(())
    }
    fn sample(&self, id: u32, s: MeshSettings) -> Result<MeshSample> {
        let _t = performance::span("mesh_ms");
        performance::add("mesh_passes", 1.);
        let data = self.display_data(id, s, 0)?;
        super::mesh::indexed(data.as_slice(), s)
    }
    fn sample_ordered(&self, id: u32, s: MeshSettings, hint: &mut u32) -> Result<MeshSample> {
        let _t = performance::span("mesh_ms");
        performance::add("mesh_passes", 1.);
        let data = self.display_data(id, s, 7 + (*hint).min(50000))?;
        if let &[-7., face, skipped] = data.as_slice() {
            if !(1.0..=50000.).contains(&face)
                || face.fract() != 0.
                || skipped < 0.
                || skipped.fract() != 0.
            {
                return Err("invalid missing face hint".into());
            }
            *hint = face as u32;
            performance::add("mesh_faces_short_circuited", skipped);
            return Err("unmeshed face (mesh_sample)".into());
        }
        *hint = 0;
        super::mesh::indexed(data.as_slice(), s)
    }
    fn recovery(&self, id: u32, s: MeshSettings, pass: u32) -> Result<RecoveryMesh> {
        let _t = performance::span("recovery_task_ms");
        performance::add("recovery_passes", 1.);
        let data = self.display_data(id, s, pass + 3)?;
        super::mesh::detailed(data.as_slice(), s)
    }
}
impl FrozenCatalog<'_> {
    fn display_data(&self, id: u32, s: MeshSettings, pass: u32) -> Result<ReplyData> {
        let v = [
            id as f64,
            s.deflection,
            s.boundary_angle,
            s.interior_angle,
            s.triangle_limit as f64,
            f64::from(s.shading),
        ];
        let req = RequestV2 {
            input: &self.ptr,
            n: 1,
            values: v.as_ptr(),
            count: v.len(),
            tag: pass,
            ..RequestV2::new(Operation::MeshLocal)
        };
        let mut r = Reply::new();
        // SAFETY: the view keeps the input live. All other buffers are owned
        // by this thread, the call is synchronous and returns data only.
        unsafe { (self.invoke)(&mut r, &req) };
        let data = reply_data(&r, Operation::MeshSample, self.invoke)?;
        if r.kind != 2 || data.as_slice().iter().any(|v| !v.is_finite()) {
            return Err("invalid mesh sample response".into());
        }
        Ok(data)
    }
}
pub struct OcctKernel(Rc<Invoke>);
impl OcctKernel {
    pub(super) fn frozen_catalog<'a>(&self, file: &'a Shape) -> Option<Box<dyn CatalogView + 'a>> {
        if file.1.is_some() || !Rc::ptr_eq(&self.0, &file.0.session) {
            return None;
        }
        let view = FrozenCatalog {
            ptr: file.0.ptr,
            invoke: *self.0,
            owner: std::marker::PhantomData,
        };
        Some(Box::new(view))
    }
    pub fn new() -> Result<Self> {
        static API: OnceLock<Result<Invoke>> = OnceLock::new();
        Ok(Self(Rc::new(API.get_or_init(load).clone()?)))
    }
    pub(super) fn located(&self, local: &Shape, pose: geometry::Frame) -> Result<Shape> {
        if !Rc::ptr_eq(&self.0, &local.0.session) {
            return Err("foreign session handle".into());
        }
        let pose = local.1.as_ref().map_or(pose, |old| pose.compose(old.pose));
        Ok(Shape(
            local.0.clone(),
            Some(Rc::new(Location {
                pose,
                located: Default::default(),
            })),
        ))
    }
    pub(super) fn call(
        &self,
        name: Operation,
        input: &[&Shape],
        v: &[f64],
        path: Option<&Path>,
        feature: u32,
    ) -> Result<(Option<Shape>, Vec<f64>)> {
        let (s, data) = self.call_buffer(name, input, v, path, feature)?;
        Ok((s, data.as_slice().to_vec()))
    }
    pub(super) fn call_buffer(
        &self,
        name: Operation,
        input: &[&Shape],
        v: &[f64],
        path: Option<&Path>,
        feature: u32,
    ) -> Result<(Option<Shape>, ReplyData)> {
        if input.iter().any(|s| !Rc::ptr_eq(&self.0, &s.0.session)) {
            return Err("foreign session handle".into());
        }
        if v.iter().any(|x| !x.is_finite()) {
            return Err("non-finite geometry".into());
        }
        let shapes: Vec<_> = input.iter().map(|s| s.ptr(self)).collect::<Result<_>>()?;
        let file = CString::new(
            path.unwrap_or(Path::new(""))
                .to_str()
                .ok_or("non UTF-8 path")?,
        )
        .map_err(|e| e.to_string())?;
        let mut r = Reply::new();
        // SAFETY: all inputs live through the synchronous bridge call.
        unsafe {
            let req = RequestV2 {
                input: shapes.as_ptr(),
                n: shapes.len(),
                values: v.as_ptr(),
                count: v.len(),
                path: file.as_ptr(),
                tag: feature,
                ..RequestV2::new(name)
            };
            (self.0)(&mut r, &req);
        }
        let data = reply_data(&r, name, *self.0)?;
        let s = (!r.shape.is_null()).then(|| {
            let mut warnings: Vec<_> = input
                .iter()
                .flat_map(|s| s.0.warnings.iter().cloned())
                .collect();
            if r.warning[0] != 0 {
                // The bridge always terminates the fixed-size warning buffer.
                let text = unsafe { CStr::from_ptr(r.warning.as_ptr()) }.to_string_lossy();
                use std::sync::atomic::{AtomicU64, Ordering};
                static NEXT: AtomicU64 = AtomicU64::new(1);
                warnings.extend(text.lines().map(|msg| fanshape_kernel::WarningEvent {
                    id: NEXT.fetch_add(1, Ordering::Relaxed),
                    message: format!("{name}: {msg}"),
                }));
            }
            warnings.sort_unstable_by_key(|w| w.id);
            warnings.dedup_by_key(|w| w.id);
            Shape(
                Rc::new(Raw {
                    measured: Default::default(),
                    ptr: r.shape,
                    session: self.0.clone(),
                    warnings,
                }),
                None,
            )
        });
        if r.kind
            != (if s.is_some() {
                1
            } else if data.count == 0 {
                0
            } else {
                2
            })
        {
            return Err("invalid result kind".into());
        }
        Ok((s, data))
    }
    pub(super) fn data(&self, name: Operation, input: &[&Shape], v: &[f64]) -> Result<Vec<f64>> {
        let data = self.call(name, input, v, None, 0)?.1;
        let valid = match name {
            Operation::ReferenceBounds | Operation::ExactBounds => data.len() == 6,
            Operation::Summary => matches!(data.len(), 17 | 21),
            Operation::History => data.len().is_multiple_of(2),
            Operation::Equivalent => matches!(data.as_slice(), [0.] | [1.]),
            Operation::Thickness => !data.is_empty() && data.len().is_multiple_of(12),
            Operation::Distance => data.len() == 1,
            Operation::Closest => data.len() == 7,
            Operation::PathInfo => data.len() >= 9,
            Operation::Section | Operation::Footprint | Operation::Overlap => data.len() == 2,
            Operation::Nesting => data.len() == input.len() * 2,
            Operation::Faces => data.len().is_multiple_of(11),
            Operation::Topology => data.len() >= 2,
            Operation::EllipseInfo => data.len().is_multiple_of(15),
            Operation::Edges => data.len().is_multiple_of(16),
            Operation::Mesh => !data.is_empty() && data.len().is_multiple_of(9),
            Operation::MeshSample => data.len() >= 12 && (data.len() - 3).is_multiple_of(9),
            _ => false,
        };
        if !valid || data.iter().any(|x| !x.is_finite()) {
            return Err(format!("invalid {name} response from geometry bridge").into());
        }
        Ok(data)
    }
}
impl Shape {
    pub(super) fn warning_events(&self) -> &[fanshape_kernel::WarningEvent] {
        &self.0.warnings
    }
    pub(super) fn warnings(&self) -> Vec<String> {
        let mut messages: Vec<_> = self.0.warnings.iter().map(|w| w.message.clone()).collect();
        messages.sort();
        messages.dedup();
        messages
    }
}
