use std::path::{Path, PathBuf};

pub const PROGRAM_ENDING: &str = ".exe";

pub fn start_at_login(
    _program: &Path,
    _arguments: &[&str],
    _log: &Path,
) -> Result<PathBuf, String> {
    Err("squire starts chats at login only on a Mac".to_owned())
}
