use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const ANY_EXECUTE_PERMISSION: u32 = 0o111;

pub fn program_named_by(word: &str) -> String {
    word.rsplit('/').next().unwrap_or(word).to_owned()
}

pub fn is_a_path(word: &str) -> bool {
    word.contains('/')
}

pub fn runs_without_a_shell(file: &Path) -> bool {
    std::fs::metadata(file)
        .is_ok_and(|found| found.permissions().mode() & ANY_EXECUTE_PERMISSION != 0)
}

pub fn as_shell_text(_file: &Path, text: String) -> String {
    text
}

pub fn options_of_a_launcher(_program: &str) -> Option<&'static [&'static str]> {
    None
}

pub fn command_another_shell_runs(_program: &str, _words: &[String]) -> Option<String> {
    None
}

pub fn script_file_another_shell_runs<'a>(_program: &str, _words: &'a [String]) -> Option<&'a str> {
    None
}
