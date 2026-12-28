//! Local IPC over preconnected inherited handles. The child
//! never receives the caller’s stdio. A bounded wait covers both writing and reading.
use fanshape_core::performance::{self, Metrics};
use fanshape_core::{
    Engine,
    session::{Backend, BuildInput, IsolatedTask, Request, Response, install_task_runner},
};
use fanshape_lang::{Error, Result};
use fanshape_occt::OcctKernel;
#[cfg(unix)]
use std::os::fd::{AsFd, OwnedFd};
#[cfg(windows)]
use std::os::windows::{
    io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    process::CommandExt,
};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

struct Channel {
    input: File,
    output: File,
}

#[cfg(unix)]
fn channel(command: &mut Command) -> io::Result<Channel> {
    let (a, b) = std::os::unix::net::UnixStream::pair()?;
    let input = File::from(OwnedFd::from(a));
    command.stdin(OwnedFd::from(b)).stderr(Stdio::null());
    Ok(Channel {
        output: input.try_clone()?,
        input,
    })
}

#[cfg(windows)]
fn channel(command: &mut Command) -> io::Result<Channel> {
    // A restricted token can create a named-pipe server yet be denied when
    // opening its client by name. Ask the OS for already paired anonymous
    // handles. No ACL changes, filesystem IPC, or worker isolation fallback.
    let (requests, output) = io::pipe()?;
    let (input, replies) = io::pipe()?;
    // Reserve the child's private error handle for framed replies. OCCT can
    // print progress on stdout. A stray diagnostic must fail framing closed.
    command.stdin(requests).stderr(replies);
    Ok(Channel {
        input: OwnedHandle::from(input).into(),
        output: OwnedHandle::from(output).into(),
    })
}
// A logical message ends with an empty chunk. Sequence numbers are scoped to a
// message; reject truncated, reordered and over-budget messages before dispatch.
const CHUNK: usize = 256 * 1024;
struct Chunks<'a> {
    file: &'a mut File,
    seq: u32,
}
impl Write for Chunks<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = buf.len().min(CHUNK);
        self.file.write_all(&self.seq.to_le_bytes())?;
        self.file.write_all(&(n as u32).to_le_bytes())?;
        self.file.write_all(&buf[..n])?;
        self.seq = self
            .seq
            .checked_add(1)
            .ok_or_else(|| io::Error::other("IPC sequence overflow"))?;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn send<T: serde::Serialize>(file: &mut File, data: &T) -> io::Result<()> {
    let mut chunks = Chunks { file, seq: 0 };
    {
        let mut writer = io::BufWriter::with_capacity(CHUNK, &mut chunks);
        serde_json::to_writer(&mut writer, data)?;
        writer.flush()?;
    }
    chunks.write(&[]).map(drop)
}
fn read<T: serde::de::DeserializeOwned>(file: &mut File) -> io::Result<T> {
    let mut data = Vec::new();
    for seq in 0..u32::MAX {
        let mut header = [0; 8];
        file.read_exact(&mut header)?;
        let n = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        let start = data.len();
        if header[..4] != seq.to_le_bytes()
            || n > CHUNK
            || start.saturating_add(n) > memory_bytes() / 2
        {
            return Err(io::Error::other("invalid or oversized IPC chunk"));
        }
        if n == 0 {
            return Ok(serde_json::from_slice(&data)?);
        }
        data.try_reserve(n).map_err(io::Error::other)?;
        data.resize(start + n, 0);
        file.read_exact(&mut data[start..])?;
    }
    Err(io::Error::other("IPC sequence overflow"))
}
fn fault(e: impl ToString) -> Error {
    Error::new("E_KERNEL", e.to_string())
}
fn memory_bytes() -> usize {
    fanshape_lang::ResourceBudget::current().bytes()
}

#[cfg(target_os = "linux")]
fn memory_job() -> io::Result<()> {
    let bytes = memory_bytes() as libc::rlim_t;
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: pointers refer to initialized structures in this worker only.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_AS, &mut limit) != 0 {
            return Err(io::Error::last_os_error());
        }
        limit.rlim_cur = bytes.min(limit.rlim_max).min(limit.rlim_cur);
        limit.rlim_max = limit.rlim_cur;
        if libc::setrlimit(libc::RLIMIT_AS, &limit) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn memory_job() -> io::Result<()> {
    fn resident_bytes() -> io::Result<u64> {
        let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
        let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
        // SAFETY: inspect only ourselves and only read a complete native task record.
        unsafe {
            if libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDTASKINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            ) != size
            {
                return Err(io::Error::last_os_error());
            }
            Ok(info.assume_init().pti_resident_size)
        }
    }
    resident_bytes()?;
    let limit = memory_bytes() as u64;
    // Darwin reserves large virtual address ranges. Monitor actual RSS instead.
    thread::Builder::new()
        .name("worker-rss".into())
        .spawn(move || {
            loop {
                if !matches!(resident_bytes(), Ok(bytes) if bytes <= limit) {
                    std::process::exit(1);
                }
                thread::sleep(Duration::from_millis(50));
            }
        })?;
    Ok(())
}

#[cfg(windows)]
/// Cap private committed memory, including native OCCT allocations. An
/// allocation failure is isolated to this worker and replay uses a fresh job.
fn memory_job() -> io::Result<OwnedHandle> {
    use windows_sys::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
        | JOB_OBJECT_LIMIT_JOB_MEMORY
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    limits.JobMemoryLimit = memory_bytes();
    limits.ProcessMemoryLimit = memory_bytes();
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
// Measure actual CPU consumed by all worker threads. Report the ratio of
// totals, not the sum of per-request utilizations, on multi-request commands.
#[cfg(windows)]
fn cpu_ms() -> Option<f64> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: current-process pseudo-handle, and four disjoint output slots.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )
    };
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    (ok != 0).then(|| (ticks(kernel) + ticks(user)) as f64 / 10000.)
}
#[cfg(unix)]
fn cpu_ms() -> Option<f64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: only access the struct when getrusage succeeded.
    let usage = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return None;
        }
        usage.assume_init()
    };
    let ms = |t: libc::timeval| t.tv_sec as f64 * 1000. + t.tv_usec as f64 / 1000.;
    Some(ms(usage.ru_utime) + ms(usage.ru_stime))
}
#[cfg(windows)]
fn peak_rss() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut info = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of_val(&info) as u32;
    // SAFETY: the current pseudo-handle stays live; info is a sized output record.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut info, size) };
    (ok != 0).then_some(info.PeakWorkingSetSize as u64)
}
#[cfg(unix)]
fn peak_rss() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: only read the output after getrusage initializes it successfully.
    let peak = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return None;
        }
        usage.assume_init().ru_maxrss as u64
    };
    Some(if cfg!(target_os = "macos") {
        peak
    } else {
        peak * 1024
    })
}
pub fn worker() -> io::Result<()> {
    let startup = performance::span("worker_init_ms");
    #[cfg(unix)]
    let mut pipe = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    #[cfg(windows)]
    let mut pipe = File::from(io::stdin().as_handle().try_clone_to_owned()?);
    #[cfg(unix)]
    let mut replies = pipe.try_clone()?;
    #[cfg(windows)]
    let mut replies = File::from(io::stderr().as_handle().try_clone_to_owned()?);
    install_task_runner(run_task);
    let job = memory_job();
    let mut engine = job
        .as_ref()
        .map_err(|e| fault(format!("worker memory limit: {e}")))
        .and_then(|_| {
            OcctKernel::new()
                .and_then(|k| {
                    k.configure_worker_pool()?;
                    Ok(Engine::new(k))
                })
                .map_err(fault)
        });
    drop(startup);
    while let Ok(req) = read::<Request>(&mut pipe) {
        let timer = performance::span("worker_ms");
        let cpu = performance::enabled().then(cpu_ms).flatten();
        let mut result = match &mut engine {
            Ok(e) => e.request(req),
            Err(e) => Err(e.clone()),
        };
        if let Ok(Response::Built(build)) = &mut result
            && let Some(p) = &mut build.profile
        {
            p["worker_build_peak_rss_bytes"] = serde_json::json!(peak_rss());
        }
        drop(timer);
        if let Some(start) = cpu
            && let Some(end) = cpu_ms()
        {
            performance::add("worker_cpu_ms", (end - start).max(0.));
        }
        let peak = performance::enabled().then(peak_rss).flatten();
        send(&mut replies, &(result, performance::take(), peak))?;
    }
    Ok(())
}
type Reply = (Result<Response>, Metrics, Option<u64>);
fn run_task(
    task: IsolatedTask,
    budget: fanshape_lang::ResourceBudget,
) -> Result<serde_json::Value> {
    let member = matches!(task, IsolatedTask::CheckMember { .. });
    let mut p = budget
        .scoped(|| Process::spawn(&std::env::current_exe()?, true))
        .map_err(fault)?;
    p.exchange_inner(
        Request::Isolated(Box::new(task)),
        Duration::from_millis(budget.timeout_ms),
        member,
    )?
    .report()
}
struct Process {
    nested: bool,
    child: Child,
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<io::Result<Reply>>,
}
impl Process {
    fn spawn(program: &Path, nested: bool) -> io::Result<Self> {
        let _spawn = performance::span("spawn_ms");
        let mut command = Command::new(program);
        // glibc can reserve 64 MiB per thread arena against RLIMIT_AS.
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        if fanshape_lang::ResourceBudget::current().memory_mb <= 256 {
            command.env("MALLOC_ARENA_MAX", "1");
        }
        let mut wire = channel(&mut command)
            .map_err(|e| io::Error::new(e.kind(), format!("worker IPC: {e}")))?;
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        #[cfg(unix)]
        if !nested {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command
            .arg("--jobs")
            .arg(if nested { 1 } else { performance::jobs() }.to_string());
        if performance::enabled() {
            command.arg("--worker-profile");
        }
        if !nested && let Some(dir) = performance::cache() {
            command.arg("--cad-cache").arg(dir);
        }
        let child = command
            .arg("__worker")
            .env(
                "FANSHAPE_MEMORY_MB",
                fanshape_lang::ResourceBudget::current()
                    .memory_mb
                    .to_string(),
            )
            .env(
                "FANSHAPE_TIMEOUT_MS",
                fanshape_lang::ResourceBudget::current()
                    .timeout_ms
                    .to_string(),
            )
            .stdout(Stdio::null())
            .spawn()
            .map_err(|e| io::Error::new(e.kind(), format!("worker launch: {e}")))?;
        // Do not leave parent copies of the child ends open on disconnect.
        drop(command);
        let (tx, requests) = mpsc::channel::<Request>();
        let (responses, rx) = mpsc::channel();
        let budget = fanshape_lang::ResourceBudget::current();
        thread::spawn(move || {
            budget.scoped(|| {
                for req in requests {
                    let r = send(&mut wire.output, &req)
                        .and_then(|_| read::<Reply>(&mut wire.input))
                        .map(|(reply, metrics, peak)| {
                            (reply.and_then(|r| req.check_response(r)), metrics, peak)
                        });
                    if responses.send(r).is_err() {
                        break;
                    }
                }
            })
        });
        Ok(Self {
            child,
            tx,
            rx,
            nested,
        })
    }
    fn exchange(&mut self, r: Request, timeout: Duration) -> Result<Response> {
        self.exchange_inner(r, timeout, false)
    }
    fn exchange_inner(&mut self, r: Request, timeout: Duration, member: bool) -> Result<Response> {
        let now = std::time::Instant::now();
        self.tx.send(r).map_err(fault)?;
        let (reply, metrics, peak) = self
            .rx
            .recv_timeout(timeout)
            .map_err(|e| {
                if member && e == mpsc::RecvTimeoutError::Timeout {
                    performance::add("member_timeouts", 1.);
                    Error::new(
                        "E_CHECK_TIMEOUT",
                        format!(
                            "member check exceeded {} ms; result indeterminate",
                            timeout.as_millis()
                        ),
                    )
                } else {
                    fault(format!("worker timeout or disconnected: {e}"))
                }
            })?
            .map_err(fault)?;
        performance::add(
            "ipc_and_wait_ms",
            (now.elapsed().as_secs_f64() * 1000.
                - metrics.get("worker_ms").copied().unwrap_or_default()
                - metrics.get("worker_init_ms").copied().unwrap_or_default())
            .max(0.),
        );
        for (key, value) in metrics {
            if self.nested
                && matches!(
                    key.as_str(),
                    "worker_ms"
                        | "worker_init_ms"
                        | "worker_cpu_ms"
                        | "parse_ms"
                        | "step_plan_ms"
                        | "root_transfer_ms"
                )
            {
                performance::add(&format!("child_{key}"), value);
            } else {
                performance::add(&key, value);
            }
        }
        if let Some(bytes) = peak {
            performance::peak(
                if self.nested {
                    "child_peak_rss_bytes"
                } else {
                    "worker_peak_rss_bytes"
                },
                bytes as f64,
            );
        }
        reply
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        #[cfg(unix)]
        if !self.nested
            && let Ok(pid) = i32::try_from(self.child.id())
        {
            // SAFETY: the top-level worker owns a fresh private process group.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub struct Isolated {
    timeout: Duration,
    #[cfg(test)]
    pub(crate) stop: std::rc::Rc<std::cell::Cell<bool>>,
    process: Option<Process>,
    committed: Option<Arc<BuildInput>>,
}
impl Default for Isolated {
    fn default() -> Self {
        let ms = fanshape_lang::ResourceBudget::current().timeout_ms;
        Self::with_timeout(Duration::from_millis(ms))
    }
}
impl Isolated {
    pub(crate) fn with_timeout(timeout: Duration) -> Self {
        Self {
            timeout,
            process: None,
            committed: None,
            #[cfg(test)]
            stop: Default::default(),
        }
    }
    fn start(&mut self) -> Result<()> {
        #[cfg(test)]
        if let Some(exe) = option_env!("CARGO_BIN_EXE_fanshape") {
            return self.restart(Path::new(exe)).map(drop);
        }
        self.restart(&std::env::current_exe().map_err(fault)?)
            .map(drop)
    }
    pub(crate) fn restart(&mut self, program: &Path) -> Result<Option<Response>> {
        let mut p = Process::spawn(program, false).map_err(fault)?;
        let replay = self
            .committed
            .as_ref()
            .map(|input| p.exchange(Request::replay(input), self.timeout))
            .transpose()?;
        self.process = Some(p);
        Ok(replay)
    }
}
impl Backend for Isolated {
    fn request(&mut self, r: Request) -> Result<Response> {
        if self.process.is_none() {
            self.start()?
        }
        #[cfg(test)]
        if self.stop.replace(false) {
            let worker = &mut self.process.as_mut().expect("worker not started").child;
            worker.kill().unwrap();
            worker.wait().unwrap();
        }
        let next = r.replay_after_success(&self.committed);
        let response = self
            .process
            .as_mut()
            .ok_or_else(|| fault("worker not started"))?
            .exchange(r, self.timeout);
        match &response {
            Ok(_) => self.committed = next,
            Err(e) if e.code == "E_KERNEL" => {
                self.process = None;
                let _ = self.start();
            }
            _ => (),
        }
        response
    }
}

#[cfg(test)]
mod chunk_tests {
    use super::*;
    use std::io::{Seek, SeekFrom};
    #[test]
    fn multiple_messages_and_split_utf8_roundtrip() {
        let mut file = tempfile::tempfile().unwrap();
        let msg = "大装配".repeat(CHUNK / 3);
        send(&mut file, &msg).unwrap();
        send(&mut file, &42).unwrap();
        file.rewind().unwrap();
        assert_eq!(read::<String>(&mut file).unwrap(), msg);
        assert_eq!(read::<i32>(&mut file).unwrap(), 42);
        file.seek(SeekFrom::Start((CHUNK + 8) as u64)).unwrap();
        file.write_all(&0u32.to_le_bytes()).unwrap();
        file.rewind().unwrap();
        assert!(read::<String>(&mut file).is_err());
        file.set_len(12).unwrap();
        file.rewind().unwrap();
        assert!(read::<String>(&mut file).is_err());
    }
}
