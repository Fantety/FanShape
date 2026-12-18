//! One local duplex pipe passed as a preconnected, inherited handle. The child
//! never receives MCP stdio. A bounded wait covers both writing and reading.
use induforge_core::{
    Engine,
    session::{Backend, Request, Response},
};
use induforge_lang::{Error, Result};
use induforge_occt::OcctKernel;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
};
fn channel() -> io::Result<(File, File)> {
    let name = format!(
        r"\\.\pipe\induforge-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: null-terminated live name. File assumes exclusive ownership of the returned handle.
    let server = unsafe {
        let h = CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            65536,
            0,
            std::ptr::null(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_handle(h)
    };
    let client = OpenOptions::new().read(true).write(true).open(name)?;
    Ok((server, client))
}
fn send<T: serde::Serialize>(file: &mut File, data: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(data)?;
    file.write_all(&(bytes.len() as u32).to_le_bytes())?;
    file.write_all(&bytes)
}
fn read<T: serde::de::DeserializeOwned>(file: &mut File) -> io::Result<T> {
    let mut header = [0; 4];
    file.read_exact(&mut header)?;
    let len = u32::from_le_bytes(header) as usize;
    if len > 32 * 1024 * 1024 {
        return Err(io::Error::other("oversized frame"));
    }
    let mut data = vec![0; len];
    file.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn fault(e: impl ToString) -> Error {
    Error::new("E_KERNEL", e.to_string())
}
/// Cap private committed memory, including native OCCT allocations. An
/// allocation failure is isolated to this worker and replay uses a fresh job.
fn memory_job() -> io::Result<OwnedHandle> {
    use windows_sys::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};
    let mb = std::env::var("INDUFORGE_MEMORY_MB")
        .ok()
        .and_then(|m| m.parse::<usize>().ok())
        .filter(|m| (128..=65536).contains(m))
        .unwrap_or(2048);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.ProcessMemoryLimit = mb * 1024 * 1024;
    // SAFETY: a new anonymous job, owned here. The kernel copies the sized
    // structure synchronously. The pseudo process handle is never closed.
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(handle);
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(job.as_raw_handle(), GetCurrentProcess()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}
pub fn worker() -> io::Result<()> {
    let mut pipe = File::from(io::stdin().as_handle().try_clone_to_owned()?);
    let job = memory_job();
    let mut engine = job
        .as_ref()
        .map_err(fault)
        .and_then(|_| OcctKernel::new().map(Engine::new).map_err(fault));
    while let Ok(req) = read::<Request>(&mut pipe) {
        let result = match &mut engine {
            Ok(e) => e.request(req),
            Err(e) => Err(e.clone()),
        };
        send(&mut pipe, &result)?;
    }
    Ok(())
}
struct Process {
    child: Child,
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<io::Result<Result<Response>>>,
}
impl Process {
    fn spawn() -> io::Result<Self> {
        let (mut server, client) = channel()?;
        let child = Command::new(std::env::current_exe()?)
            .arg("__worker")
            .stdin(Stdio::from(client))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()?;
        let (tx, requests) = mpsc::channel::<Request>();
        let (responses, rx) = mpsc::channel();
        thread::spawn(move || {
            for req in requests {
                let r = send(&mut server, &req)
                    .and_then(|_| read::<Result<Response>>(&mut server))
                    .map(|reply| reply.and_then(|r| req.check_response(r)));
                if responses.send(r).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, tx, rx })
    }
    fn exchange(&mut self, r: Request) -> Result<Response> {
        self.tx.send(r).map_err(fault)?;
        let ms = std::env::var("INDUFORGE_TIMEOUT_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(60000);
        self.rx
            .recv_timeout(Duration::from_millis(ms))
            .map_err(|e| fault(format!("worker timeout or disconnected: {e}")))?
            .map_err(fault)?
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[derive(Default)]
pub struct Isolated {
    process: Option<Process>,
    committed: Option<String>,
}
impl Isolated {
    fn start(&mut self) -> Result<()> {
        let mut p = Process::spawn().map_err(fault)?;
        if let Some(src) = &self.committed {
            p.exchange(Request::Build(src.clone()))?;
        }
        self.process = Some(p);
        Ok(())
    }
}
impl Backend for Isolated {
    fn request(&mut self, r: Request) -> Result<Response> {
        if self.process.is_none() {
            self.start()?
        }
        let next = match &r {
            Request::Build(s) => Some(Some(s.clone())),
            Request::Clear => Some(None),
            _ => None,
        };
        let response = self
            .process
            .as_mut()
            .ok_or_else(|| fault("worker not started"))?
            .exchange(r);
        match &response {
            Ok(_) => {
                if let Some(next) = next {
                    self.committed = next
                }
            }
            Err(e) if e.code == "E_KERNEL" => {
                self.process = None;
                let _ = self.start();
            }
            _ => (),
        }
        response
    }
}
