use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};

use process_wrap::std::{ChildWrapper, CommandWrap, CreationFlags, JobObject};
use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT, WAIT_TIMEOUT};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_SYNCHRONIZE,
};

pub fn keep_own_pipes_from_other_processes() {
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe {
            SetHandleInformation(GetStdHandle(stream), HANDLE_FLAG_INHERIT, 0);
        }
    }
}

pub fn start_apart_from_the_session(command: &mut Command) -> io::Result<Child> {
    command.creation_flags(CREATE_NO_WINDOW).spawn()
}

pub struct ProcessThatLaunched(Option<OwnedHandle>);

impl ProcessThatLaunched {
    pub fn with_id(id: u32) -> Self {
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, id) };
        Self((!process.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(process) }))
    }

    pub fn has_ended(&self) -> bool {
        self.0.as_ref().is_none_or(|process| unsafe {
            WaitForSingleObject(process.as_raw_handle(), 0) != WAIT_TIMEOUT
        })
    }
}

pub struct AgentAtWork(Box<dyn ChildWrapper>);

impl AgentAtWork {
    pub fn start(claude: Command) -> io::Result<Self> {
        CommandWrap::from(claude)
            .wrap(CreationFlags(CREATE_NO_WINDOW))
            .wrap(JobObject)
            .spawn()
            .map(Self)
    }

    pub fn has_ended(&mut self) -> io::Result<bool> {
        self.0.inner_mut().try_wait().map(|status| status.is_some())
    }

    pub fn stop_with_every_process_it_started(&mut self) {
        let _ = self.0.start_kill();
        let _ = self.0.wait();
    }
}
