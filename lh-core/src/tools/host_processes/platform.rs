use process_wrap::std::{ChildWrapper, CommandWrap};
use sysinfo::{Process, System};

#[cfg(unix)]
use super::exit_grace::happens_within_exit_grace;

#[cfg(unix)]
pub(super) fn lead_own_process_tree(wrapped: &mut CommandWrap) {
    use process_wrap::std::ProcessGroup;

    wrapped.wrap(ProcessGroup::leader());
}

#[cfg(windows)]
pub(super) fn lead_own_process_tree(wrapped: &mut CommandWrap) {
    use process_wrap::std::{CreationFlags, JobObject};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    wrapped.wrap(CreationFlags(CREATE_NO_WINDOW));
    wrapped.wrap(JobObject);
}

#[cfg(unix)]
pub(super) fn current_terminal_session() -> Option<u32> {
    nix::unistd::getsid(None)
        .ok()
        .and_then(|session| u32::try_from(session.as_raw()).ok())
}

#[cfg(windows)]
pub(super) fn current_terminal_session() -> Option<u32> {
    None
}

#[cfg(unix)]
pub(super) fn belongs_to_tree(process: &Process, leader: u32, _system: &System) -> bool {
    process_id(process.pid().as_u32())
        .and_then(|pid| nix::unistd::getpgid(Some(pid)).ok())
        .is_some_and(|group| u32::try_from(group.as_raw()) == Ok(leader))
}

#[cfg(windows)]
pub(super) fn belongs_to_tree(process: &Process, leader: u32, system: &System) -> bool {
    const MAX_ANCESTORS: usize = 64;

    std::iter::successors(Some(process.pid()), |pid| {
        system.process(*pid).and_then(Process::parent)
    })
    .take(MAX_ANCESTORS)
    .any(|pid| pid.as_u32() == leader)
}

#[cfg(unix)]
pub(super) fn stops_on_request(child: &mut dyn ChildWrapper) -> bool {
    let leader = child.id();
    request_exit(leader, &[]);
    happens_within_exit_grace(|| {
        let _ = child.try_wait();
        !is_running(leader)
    })
}

#[cfg(windows)]
pub(super) fn stops_on_request(_child: &mut dyn ChildWrapper) -> bool {
    false
}

#[cfg(unix)]
pub(super) fn request_exit(leader: u32, _members: &[&Process]) {
    signal_group(leader, Some(nix::sys::signal::Signal::SIGTERM));
}

#[cfg(windows)]
pub(super) fn request_exit(leader: u32, members: &[&Process]) {
    kill_tree(leader, members);
}

#[cfg(unix)]
pub(super) fn kill_tree(leader: u32, _members: &[&Process]) {
    signal_group(leader, Some(nix::sys::signal::Signal::SIGKILL));
}

#[cfg(windows)]
pub(super) fn kill_tree(_leader: u32, members: &[&Process]) {
    for process in members {
        process.kill();
    }
}

#[cfg(unix)]
pub(super) fn is_running(leader: u32) -> bool {
    signal_group(leader, None)
}

#[cfg(windows)]
pub(super) fn is_running(_leader: u32) -> bool {
    false
}

#[cfg(unix)]
fn signal_group(leader: u32, signal: Option<nix::sys::signal::Signal>) -> bool {
    process_id(leader).is_some_and(|group| nix::sys::signal::killpg(group, signal).is_ok())
}

#[cfg(unix)]
fn process_id(raw: u32) -> Option<nix::unistd::Pid> {
    i32::try_from(raw)
        .ok()
        .filter(|pid| *pid > 1)
        .map(nix::unistd::Pid::from_raw)
}
