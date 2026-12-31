//! What Windows needs for a command or a server and everything it starts: a job object holds them all.
use std::ffi::c_void;
use std::io::Error;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::ProcessStatus::*;
use windows_sys::Win32::System::Threading::*;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
impl Handle {
    fn new(h: HANDLE) -> std::io::Result<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE { Err(Error::last_os_error()) } else { Ok(Self(h)) }
    }
}
fn done(ok: i32) -> std::io::Result<()> {
    if ok == 0 { Err(Error::last_os_error()) } else { Ok(()) }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub struct Job(Handle);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    pub fn create(name: Option<&str>) -> std::io::Result<Self> {
        let name = name.map(wide);
        Handle::new(unsafe { CreateJobObjectW(null(), name.as_ref().map_or(null(), |n| n.as_ptr())) }).map(Self)
    }
    /// Whether everything in it ends when nobody holds the job any more, as when UanOps is killed.
    pub fn with_us(&self, on: bool) {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = if on { JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE } else { 0 };
        unsafe { SetInformationJobObject(self.0.0, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32) };
    }
    /// None when everything in it has ended.
    pub fn open(name: &str) -> std::io::Result<Option<Self>> {
        const QUERY_AND_TERMINATE: u32 = 0x4 | 0x8;
        match Handle::new(unsafe { OpenJobObjectW(QUERY_AND_TERMINATE, 0, wide(name).as_ptr()) }) {
            Ok(h) => Ok(Some(Self(h))),
            Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub fn kill(&self) {
        unsafe { TerminateJobObject(self.0.0, 1) };
    }
    /// How many processes run in it, and the processor time all of them have used.
    pub fn activity(&self) -> (u32, u64) {
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = size_of_val(&info) as u32;
        unsafe { QueryInformationJobObject(self.0.0, JobObjectBasicAccountingInformation, (&raw mut info).cast(), size, null_mut()) };
        (info.ActiveProcesses, (info.TotalUserTime + info.TotalKernelTime).max(0) as u64 / 10_000)
    }
    pub fn pids(&self) -> Vec<u32> {
        // Two counts of 32 bits, then the ids.
        let mut list = vec![0usize; 1 + 4096];
        let size = size_of_val(&list[..]) as u32;
        if unsafe { QueryInformationJobObject(self.0.0, JobObjectBasicProcessIdList, list.as_mut_ptr().cast::<c_void>(), size, null_mut()) } == 0 {
            return Vec::new();
        }
        let n = (list[0] >> 32).min(list.len() - 1);
        list[1..=n].iter().map(|p| *p as u32).collect()
    }
    pub fn memory_kb(&self) -> u64 {
        self.pids().into_iter().filter_map(|pid| {
            let p = Handle::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) }).ok()?;
            let mut m = PROCESS_MEMORY_COUNTERS::default();
            done(unsafe { K32GetProcessMemoryInfo(p.0, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) }).ok()?;
            Some(m.WorkingSetSize as u64 / 1024)
        }).sum()
    }
}

/// Held by everyone who is starting a program. Between its first step and its last, the program is paused, and stays that way
/// for good when UanOps ends then.
static STARTING: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// The last thing UanOps does: lets what is being started get to its job, which ends it, and begins nothing new.
pub fn finish_starts() {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    // Closing must not hang because Windows takes its time with a program.
    while std::time::Instant::now() < end {
        if let Ok(all) = STARTING.try_write() {
            return std::mem::forget(all);
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Without a console window, and in the job before it has done anything, so nothing it starts can be missed.
pub fn spawn(cmd: &mut Command, job: &Job, flags: u32) -> std::io::Result<Child> {
    held(cmd, job, flags, false)
}
fn held(cmd: &mut Command, job: &Job, flags: u32, hold: bool) -> std::io::Result<Child> {
    let _starting = STARTING.read().unwrap_or_else(|e| e.into_inner());
    let mut child = cmd.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED | flags).spawn()?;
    let process = child.as_raw_handle() as HANDLE;
    let ready = || -> std::io::Result<()> {
        done(unsafe { AssignProcessToJobObject(job.0.0, process) })?;
        if hold {
            // The name of a job is forgotten when nobody has it open. The server itself, and what it starts, does.
            let mut theirs = null_mut();
            done(unsafe { DuplicateHandle(GetCurrentProcess(), job.0.0, process, &mut theirs, 0, 1, DUPLICATE_SAME_ACCESS) })?;
        }
        resume(child.id())
    };
    if let Err(e) = ready() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(child)
}

/// `Command` does not give out the thread of what it started, so it is looked up.
fn resume(pid: u32) -> std::io::Result<()> {
    let all = Handle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) })?;
    let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
    let mut more = unsafe { Thread32First(all.0, &mut t) };
    while more != 0 {
        if t.th32OwnerProcessID == pid {
            let thread = Handle::new(unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, t.th32ThreadID) })?;
            return if unsafe { ResumeThread(thread.0) } == u32::MAX { Err(Error::last_os_error()) } else { Ok(()) };
        }
        more = unsafe { Thread32Next(all.0, &mut t) };
    }
    Err(Error::other("the new process has no thread"))
}

/// A server, which goes on when UanOps closes.
pub fn spawn_server(cmd: &mut Command, job: &Job) -> std::io::Result<Child> {
    keep_own_pipes();
    // Whatever UanOps was started from may end everything it holds. Not all of them let go.
    held(cmd, job, CREATE_BREAKAWAY_FROM_JOB, true).or_else(|e| match e.raw_os_error() {
        Some(x) if x == ERROR_ACCESS_DENIED as i32 => held(cmd, job, 0, true),
        _ => Err(e),
    })
}

/// When it was started. Together with its id, that is one process and no other.
pub fn started(child: &Child) -> u64 {
    let [mut at, mut a, mut b, mut c] = [FILETIME::default(); 4];
    unsafe { GetProcessTimes(child.as_raw_handle() as HANDLE, &mut at, &mut a, &mut b, &mut c) };
    (at.dwHighDateTime as u64) << 32 | at.dwLowDateTime as u64
}

/// The environment a program would get if it were started now, by the person rather than by us. Empty when Windows does not say.
pub fn fresh_env() -> Vec<(String, String)> {
    use windows_sys::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
    use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &mut token) } == 0 {
        return Vec::new();
    }
    let token = Handle(token);
    let mut block = null_mut();
    if unsafe { CreateEnvironmentBlock(&mut block, token.0, 0) } == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    // `NAME=value`, each with a zero at its end, and one more after the last.
    let mut at = block as *const u16;
    unsafe {
        while *at != 0 {
            let len = (0..).take_while(|&i| *at.add(i) != 0).count();
            let one = String::from_utf16_lossy(std::slice::from_raw_parts(at, len));
            out.extend(one.split_once('=').filter(|(k, _)| !k.is_empty()).map(|(k, v)| (k.to_string(), v.to_string())));
            at = at.add(len + 1);
        }
        DestroyEnvironmentBlock(block);
    }
    out
}

/// Changes with every sign-in, and signing out ends every server.
pub fn session() -> String {
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_STATISTICS, TokenStatistics};
    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return String::new();
    }
    let token = Handle(token);
    let (mut s, mut n) = (TOKEN_STATISTICS::default(), 0);
    if unsafe { GetTokenInformation(token.0, TokenStatistics, (&raw mut s).cast(), size_of::<TOKEN_STATISTICS>() as u32, &mut n) } == 0 {
        return String::new();
    }
    format!("{:x}-{:x}", s.AuthenticationId.HighPart, s.AuthenticationId.LowPart)
}

/// Windows hands a child every inheritable handle, not only its own three. Holding our output pipe, a server would keep
/// whoever reads from this program waiting until the server stops.
pub fn keep_own_pipes() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
    }
}

/// The Windows program is built without a console, so that none opens beside the window. Commands typed in a terminal have to
/// join that terminal's before they can print. Output that goes to a file or another program is left alone.
pub fn join_terminal() {
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Presses Ctrl+C for these processes. A program has to join their console for that, which UanOps itself must not do;
/// so it starts itself anew for it: `uanops agent --interrupt <pid>...`.
pub fn interrupt(pids: &[u32]) -> bool {
    unsafe {
        FreeConsole();
        if !pids.iter().any(|p| AttachConsole(*p) != 0) {
            return false;
        }
        // It comes to everyone on the console, this program too.
        SetConsoleCtrlHandler(None, 1);
        let sent = GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0;
        std::thread::sleep(std::time::Duration::from_millis(100));
        sent
    }
}
pub fn ask_to_end(pids: &[u32]) {
    let Ok(me) = std::env::current_exe() else { return };
    let mut cmd = Command::new(me);
    cmd.args(["agent", "--interrupt"]).args(pids.iter().map(u32::to_string)).creation_flags(DETACHED_PROCESS);
    if let Ok(mut c) = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        let _ = c.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_with_us_ends_when_nobody_holds_its_job() {
        let start = |with: bool| {
            let job = Job::create(None).unwrap();
            job.with_us(true);
            job.with_us(with);
            let mut cmd = Command::new("ping");
            cmd.args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null());
            spawn(&mut cmd, &job, 0).unwrap()
        };
        let (mut with, mut without) = (start(true), start(false));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while with.try_wait().unwrap().is_none() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(with.try_wait().unwrap().is_some() && without.try_wait().unwrap().is_none());
        without.kill().unwrap();
        without.wait().unwrap();
    }
}
