use std::io;
use std::os::unix::process::{parent_id, CommandExt};
use std::process::{Child, Command};

use super::process_tree::stop_with_every_process_it_started;

pub fn keep_own_pipes_from_other_processes() {}

pub fn start_apart_from_the_session(command: &mut Command) -> io::Result<Child> {
    command.process_group(0).spawn()
}

pub struct ProcessThatLaunched(u32);

impl ProcessThatLaunched {
    pub fn with_id(id: u32) -> Self {
        Self(id)
    }

    pub fn has_ended(&self) -> bool {
        parent_id() != self.0
    }
}

pub struct AgentAtWork(Child);

impl AgentAtWork {
    pub fn start(mut claude: Command) -> io::Result<Self> {
        start_apart_from_the_session(&mut claude).map(Self)
    }

    pub fn has_ended(&mut self) -> io::Result<bool> {
        self.0.try_wait().map(|status| status.is_some())
    }

    pub fn stop_with_every_process_it_started(&mut self) {
        stop_with_every_process_it_started(self.0.id());
        let _ = self.0.wait();
    }
}
