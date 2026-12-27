use std::fs;
use std::path::{Path, PathBuf};

use super::home::home_folder;

pub const PROGRAM_ENDING: &str = "";

const NAME_OF_THE_LOGIN_ENTRY: &str = "com.github.drewkiino.squire.sessions";

pub fn start_at_login(program: &Path, arguments: &[&str], log: &Path) -> Result<PathBuf, String> {
    if !cfg!(target_os = "macos") {
        return Err("squire starts chats at login only on a Mac".to_owned());
    }
    let entries = home_folder()
        .ok_or("the home folder is not known")?
        .join("Library/LaunchAgents");
    let entry = entries.join(format!("{NAME_OF_THE_LOGIN_ENTRY}.plist"));
    let words: String = std::iter::once(program.display().to_string())
        .chain(arguments.iter().map(|argument| (*argument).to_owned()))
        .map(|word| format!("    <string>{}</string>\n", as_xml_text(&word)))
        .collect();
    let search_path = as_xml_text(&std::env::var("PATH").unwrap_or_default());
    let log = as_xml_text(&log.display().to_string());
    let text = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{NAME_OF_THE_LOGIN_ENTRY}</string>
  <key>ProgramArguments</key>
  <array>
{words}  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>{search_path}</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>AbandonProcessGroup</key>
  <true/>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#
    );
    fs::create_dir_all(&entries)
        .and_then(|()| fs::write(&entry, text))
        .map_err(|error| format!("{} cannot be written: {error}", entry.display()))?;
    Ok(entry)
}

fn as_xml_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
