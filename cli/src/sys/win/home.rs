use std::path::PathBuf;

pub const HOME_VARIABLE: &str = "USERPROFILE";

pub fn home_folder() -> Option<PathBuf> {
    std::env::var_os(HOME_VARIABLE).map(PathBuf::from)
}
