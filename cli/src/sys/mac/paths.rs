use std::path::{Path, PathBuf};

pub fn path_from_a_shell(written: &str) -> PathBuf {
    PathBuf::from(written)
}

pub fn below_home(written: &str) -> Option<&str> {
    written.strip_prefix("~/")
}

pub fn as_claude_names_it(canonical: PathBuf) -> PathBuf {
    canonical
}

pub fn as_a_shell_writes_it(path: &Path) -> String {
    path.display().to_string()
}
