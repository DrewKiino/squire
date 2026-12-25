#[cfg(unix)]
mod mac;
#[cfg(unix)]
pub use mac::*;
#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;
