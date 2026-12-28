use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    path::Path,
    process::{Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use process_wrap::std::{ChildWrapper, CommandWrap};

use crate::failure_details::show;

pub struct ChildGuard {
    child: Box<dyn ChildWrapper>,
}

impl ChildGuard {
    pub fn spawn(command: Command) -> io::Result<Self> {
        show("start", &format!("{command:?}"));
        let mut wrapped = CommandWrap::from(command);
        apply_process_tree_wrappers(&mut wrapped);
        let child = wrapped.spawn()?;
        Ok(Self { child })
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    #[cfg(unix)]
    pub fn signal(&self, signal: i32) -> io::Result<()> {
        self.child.signal(signal)
    }

    pub fn start_kill(&mut self) -> io::Result<()> {
        self.child.start_kill()
    }

    pub fn kill(&mut self) -> io::Result<()> {
        self.child.kill()
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.child.wait()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }

    pub fn stdin(&mut self) -> &mut Option<std::process::ChildStdin> {
        self.child.stdin()
    }

    pub fn stdout(&mut self) -> &mut Option<std::process::ChildStdout> {
        self.child.stdout()
    }

    pub fn stderr(&mut self) -> &mut Option<std::process::ChildStderr> {
        self.child.stderr()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        terminate_child(&mut self.child);
    }
}

#[cfg(unix)]
fn terminate_child(child: &mut Box<dyn ChildWrapper>) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let _ = child.signal(15);
    let mut backoff = Duration::from_millis(10);
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(unix))]
fn terminate_child(child: &mut Box<dyn ChildWrapper>) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::std::ProcessGroup;

    wrapped.wrap(ProcessGroup::leader());
}

#[cfg(windows)]
fn apply_process_tree_wrappers(wrapped: &mut CommandWrap) {
    use process_wrap::std::{CreationFlags, JobObject};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    wrapped.wrap(CreationFlags(CREATE_NO_WINDOW));
    wrapped.wrap(JobObject);
}

#[cfg(not(any(unix, windows)))]
fn apply_process_tree_wrappers(_wrapped: &mut CommandWrap) {}

#[derive(Clone, Debug)]
pub struct ProcessResources {
    pub pid: u32,
    pub fd_count: Option<usize>,
    pub rss_bytes: Option<u64>,
    pub descendants: Vec<u32>,
}

pub fn sample_process_resources(pid: u32) -> ProcessResources {
    ProcessResources {
        pid,
        fd_count: linux_fd_count(pid),
        rss_bytes: process_rss_bytes(pid),
        descendants: descendant_pids(pid),
    }
}

pub fn descendant_pids(root_pid: u32) -> Vec<u32> {
    let system = sysinfo::System::new_all();
    let root = sysinfo::Pid::from_u32(root_pid);
    let mut children_by_parent: HashMap<sysinfo::Pid, Vec<sysinfo::Pid>> = HashMap::new();
    for (pid, process) in system.processes() {
        if process.thread_kind().is_some() {
            continue;
        }
        if let Some(parent) = process.parent() {
            children_by_parent.entry(parent).or_default().push(*pid);
        }
    }
    let mut descendants = Vec::new();
    let mut seen = HashSet::from([root]);
    let mut queue = VecDeque::from([root]);
    while let Some(parent) = queue.pop_front() {
        let children = children_by_parent.get(&parent).cloned().unwrap_or_default();
        for child in children {
            if seen.insert(child) {
                descendants.push(child.as_u32());
                queue.push_back(child);
            }
        }
    }
    descendants.sort_unstable();
    descendants
}

pub fn descendant_pids_without_threads(root_pid: u32) -> Vec<u32> {
    let system = sysinfo::System::new_all();
    descendant_pids(root_pid)
        .into_iter()
        .filter(|pid| {
            system
                .process(sysinfo::Pid::from_u32(*pid))
                .is_some_and(|process| process.thread_kind().is_none())
        })
        .collect()
}

pub fn wait_for_pid_file(path: &Path, timeout: Duration) -> u32 {
    let deadline = Instant::now() + timeout;
    loop {
        let recorded = std::fs::read_to_string(path).unwrap_or_default();
        if let Some(pid) = recorded
            .strip_suffix('\n')
            .and_then(|text| text.trim().parse::<u32>().ok())
        {
            return pid;
        }
        assert!(
            Instant::now() < deadline,
            "no process id was written to {} within {timeout:?}",
            path.display()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

pub fn wait_for_pids_gone(pids: &[u32], timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut backoff = Duration::from_millis(15);
    loop {
        let survivors: Vec<u32> = pids
            .iter()
            .copied()
            .filter(|pid| pid_exists(*pid))
            .collect();
        if survivors.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "descendant processes survived cancellation after {timeout:?}: {survivors:?}"
        );
        thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_millis(100));
    }
}

pub fn pid_exists(pid: u32) -> bool {
    pid_exists_inner(pid)
}

#[cfg(unix)]
fn pid_exists_inner(pid: u32) -> bool {
    let Ok(raw_pid) = i32::try_from(pid) else {
        return false;
    };
    match nix::sys::signal::kill(nix::unistd::Pid::from_raw(raw_pid), None) {
        Ok(()) => true,
        Err(nix::errno::Errno::EPERM) => true,
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn pid_exists_inner(pid: u32) -> bool {
    let system = sysinfo::System::new_all();
    system.process(sysinfo::Pid::from_u32(pid)).is_some()
}

pub fn linux_fd_count(pid: u32) -> Option<usize> {
    linux_fd_count_inner(pid)
}

#[cfg(target_os = "linux")]
fn linux_fd_count_inner(pid: u32) -> Option<usize> {
    std::fs::read_dir(format!("/proc/{pid}/fd"))
        .ok()
        .map(std::iter::Iterator::count)
}

#[cfg(not(target_os = "linux"))]
fn linux_fd_count_inner(_pid: u32) -> Option<usize> {
    None
}

pub fn linux_rss_bytes(pid: u32) -> Option<u64> {
    linux_rss_bytes_inner(pid)
}

#[cfg(target_os = "linux")]
fn linux_rss_bytes_inner(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let kb = status.lines().find_map(|line| {
        let value = line
            .strip_prefix("VmRSS:")
            .and_then(|rest| rest.split_whitespace().next())?;
        value.parse::<u64>().ok()
    })?;
    Some(kb * 1024)
}

#[cfg(not(target_os = "linux"))]
fn linux_rss_bytes_inner(_pid: u32) -> Option<u64> {
    None
}

fn process_rss_bytes(pid: u32) -> Option<u64> {
    if let Some(bytes) = linux_rss_bytes(pid) {
        return Some(bytes);
    }
    let system = sysinfo::System::new_all();
    system
        .process(sysinfo::Pid::from_u32(pid))
        .map(sysinfo::Process::memory)
}
