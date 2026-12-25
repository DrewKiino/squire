use std::path::{Path, PathBuf};

const TEMPORARY_FOLDER_IN_GIT_BASH: &str = "/tmp";

pub fn path_from_a_shell(written: &str) -> PathBuf {
    if let Some(below) = written
        .strip_prefix(TEMPORARY_FOLDER_IN_GIT_BASH)
        .filter(|below| below.is_empty() || below.starts_with('/'))
    {
        return std::env::temp_dir().join(below.trim_start_matches('/'));
    }
    let mut after_the_first_slash = written.strip_prefix('/').unwrap_or_default().chars();
    match (after_the_first_slash.next(), after_the_first_slash.next()) {
        (Some(drive), None | Some('/')) if drive.is_ascii_alphabetic() => PathBuf::from(format!(
            "{}:/{}",
            drive.to_ascii_uppercase(),
            after_the_first_slash.as_str()
        )),
        _ => PathBuf::from(written),
    }
}

pub fn below_home(written: &str) -> Option<&str> {
    written
        .strip_prefix("~/")
        .or_else(|| written.strip_prefix(r"~\"))
}

pub fn as_claude_names_it(canonical: PathBuf) -> PathBuf {
    dunce::simplified(&canonical).to_path_buf()
}

pub fn as_a_shell_writes_it(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}
