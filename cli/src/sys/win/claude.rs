use std::fs;
use std::path::Path;
use std::process::Command;

const CLAUDE: &str = "claude";
const MESSAGE_FILE: &str = "message.txt";

pub fn claude_command() -> Command {
    which::which(CLAUDE).map_or_else(|_| Command::new(CLAUDE), Command::new)
}

pub fn give_the_message(claude: &mut Command, text: &str, record: &Path) -> Result<(), String> {
    let message = record.join(MESSAGE_FILE);
    let opened = fs::write(&message, text)
        .and_then(|()| fs::File::open(&message))
        .map_err(|error| format!("{MESSAGE_FILE} cannot be written: {error}"))?;
    claude.stdin(opened);
    Ok(())
}
