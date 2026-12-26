use std::{
    io,
    process::{ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus},
};

use process_wrap::std::{ChildWrapper, CommandWrap};

use super::{
    platform::{lead_own_process_tree, stops_on_request},
    process_record::ProcessRecord,
};

pub(crate) struct ProcessTree {
    child: Box<dyn ChildWrapper>,
    record: Option<ProcessRecord>,
    ended: bool,
}

impl ProcessTree {
    pub(crate) fn spawn(builder: Command) -> io::Result<Self> {
        let mut wrapped = CommandWrap::from(builder);
        lead_own_process_tree(&mut wrapped);
        let child = wrapped.spawn()?;
        let record = ProcessRecord::create(child.id()).ok();
        Ok(Self {
            child,
            record,
            ended: false,
        })
    }

    pub(crate) fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin().take()
    }

    pub(crate) fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout().take()
    }

    pub(crate) fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr().take()
    }

    pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.mark_ended();
        }
        Ok(status)
    }

    pub(crate) fn leader_has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    pub(crate) fn terminate(&mut self) {
        if self.ended {
            return;
        }
        if !stops_on_request(self.child.as_mut()) {
            let _ = self.child.start_kill();
        }
        let _ = self.child.wait();
        self.mark_ended();
    }

    fn mark_ended(&mut self) {
        self.ended = true;
        self.record = None;
    }
}

impl Drop for ProcessTree {
    fn drop(&mut self) {
        self.terminate();
    }
}
