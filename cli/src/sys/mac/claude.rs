use std::path::Path;
use std::process::{Command, Stdio};

pub fn claude_command() -> Command {
    Command::new("claude")
}

pub fn give_the_message(claude: &mut Command, text: &str, _record: &Path) -> Result<(), String> {
    claude.arg(text).stdin(Stdio::null());
    Ok(())
}
