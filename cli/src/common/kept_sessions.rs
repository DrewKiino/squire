use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::sys::{claude_command, start_at_login, PROGRAM_ENDING};

const LIST_OF_KEPT_CHATS: &str = "sessions.json";
const LOG_OF_THE_START_AT_LOGIN: &str = "sessions-start.log";
const FOLDER_OF_THE_INSTALLED_PROGRAM: &str = "bin";
const LONGEST_WAIT_FOR_A_CHAT_TO_RUN: Duration = Duration::from_secs(20);
const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(500);

pub struct SquireFolders {
    pub squire: PathBuf,
    pub claude: PathBuf,
}

struct KeptChat {
    name: String,
    chat_id: String,
    background_id: String,
    folder: PathBuf,
    why_the_last_start_failed: Option<String>,
}

struct ChatClaudeKnows {
    chat_id: String,
    background_id: Option<String>,
    runs: bool,
}

pub fn keep_a_chat(
    folders: &SquireFolders,
    name: &str,
    chat_id: &str,
    folder: &Path,
) -> Result<String, String> {
    if name.trim().is_empty() || name.starts_with('-') {
        return Err("name the chat with a word, such as kiln".to_owned());
    }
    uuid::Uuid::parse_str(chat_id).map_err(|_| {
        format!("{chat_id} is not a chat id; /status inside the chat shows it as Session ID")
    })?;
    let mut kept = kept_chats(folders)?;
    if kept.iter().any(|chat| chat.name == name) {
        return Err(format!("{name} is already on the list"));
    }
    if let Some(same) = kept.iter().find(|chat| chat.chat_id == chat_id) {
        return Err(format!("this chat is already on the list as {}", same.name));
    }
    let folder = folder
        .canonicalize()
        .map_err(|error| format!("{} cannot be opened: {error}", folder.display()))?;
    let known = chats_claude_knows()?;
    if let Some(background_id) = known
        .iter()
        .filter(|chat| chat.chat_id == chat_id)
        .find_map(|chat| chat.background_id.as_deref())
    {
        return Err(format!("Claude Code already has this chat in the background; run claude stop {background_id} and claude rm {background_id}, which keep the conversation, then add it again"));
    }
    if is_open_in_a_window(&known, chat_id) {
        return Err("this chat is open in a window; close it there, then add it again".to_owned());
    }

    let project = project_folder_of_the_chat(&folders.claude, chat_id)?;
    let mut claude = claude_command();
    claude
        .current_dir(&folder)
        .args(["--bg", "--resume", chat_id, "--remote-control", name])
        .args(["--name", name]);
    let memory = project.join("memory");
    if memory.is_dir() {
        claude
            .arg("--settings")
            .arg(json!({ "autoMemoryDirectory": memory }).to_string());
    }
    let answer = answer_of(&mut claude)?;
    let background_id = wait_until_a_chat_runs(|chat| chat.chat_id == chat_id)?
        .and_then(|chat| chat.background_id)
        .ok_or_else(|| format!("Claude Code did not start the chat: {}", answer.trim()))?;
    kept.push(KeptChat {
        name: name.to_owned(),
        chat_id: chat_id.to_owned(),
        background_id: background_id.clone(),
        folder,
        why_the_last_start_failed: None,
    });
    write_kept_chats(folders, &kept)?;
    Ok(format!("{name} runs in the background as {background_id}.\nPin it once so Claude Code does not stop it when it is idle: run claude agents, select {name} and press Ctrl+T."))
}

pub fn list_of_the_kept_chats(folders: &SquireFolders) -> Result<String, String> {
    let kept = kept_chats(folders)?;
    if kept.is_empty() {
        return Ok("no chats are kept; add one with squire sessions add NAME CHAT_ID".to_owned());
    }
    let known = chats_claude_knows()?;
    let longest_name = kept.iter().map(|chat| chat.name.len()).max().unwrap_or(0);
    let lines: Vec<String> = kept
        .iter()
        .map(|chat| {
            let state = match (&chat.why_the_last_start_failed, runs(&known, chat)) {
                (_, true) => "running".to_owned(),
                (Some(why), false) => format!("failed: {why}"),
                (None, false) => "stopped".to_owned(),
            };
            format!(
                "{:longest_name$}  {}  {}  {state}",
                chat.name,
                chat.background_id,
                chat.folder.display()
            )
        })
        .collect();
    Ok(lines.join("\n"))
}

pub fn start_kept_chats(folders: &SquireFolders, only: Option<&str>) -> Result<String, String> {
    let mut kept = kept_chats(folders)?;
    if let Some(name) = only {
        if !kept.iter().any(|chat| chat.name == name) {
            return Err(format!("{name} is not on the list"));
        }
    }
    let known = chats_claude_knows()?;
    let mut lines = Vec::new();
    let mut every_start_worked = true;
    for chat in kept
        .iter_mut()
        .filter(|chat| only.is_none_or(|name| chat.name == name))
    {
        if runs(&known, chat) {
            chat.why_the_last_start_failed = None;
            lines.push(format!("{} already runs", chat.name));
            continue;
        }
        chat.why_the_last_start_failed = start_a_stopped_chat(&known, chat).err();
        lines.push(match &chat.why_the_last_start_failed {
            None => format!("{} started", chat.name),
            Some(why) => {
                every_start_worked = false;
                format!("{} failed: {why}", chat.name)
            }
        });
    }
    write_kept_chats(folders, &kept)?;
    let report = lines.join("\n");
    if every_start_worked {
        Ok(report)
    } else {
        Err(report)
    }
}

pub fn stop_keeping_a_chat(folders: &SquireFolders, name: &str) -> Result<String, String> {
    let mut kept = kept_chats(folders)?;
    let place = kept
        .iter()
        .position(|chat| chat.name == name)
        .ok_or_else(|| format!("{name} is not on the list"))?;
    let chat = kept.remove(place);
    let known = chats_claude_knows()?;
    if runs(&known, &chat) {
        answer_of(claude_command().args(["stop", &chat.background_id]))?;
    }
    if known
        .iter()
        .any(|found| found.background_id.as_deref() == Some(&chat.background_id))
    {
        answer_of(claude_command().args(["rm", &chat.background_id]))?;
    }
    write_kept_chats(folders, &kept)?;
    Ok(format!(
        "{name} is stopped and off the list; claude --resume {} still opens the conversation",
        chat.chat_id
    ))
}

pub fn start_the_kept_chats_at_login(folders: &SquireFolders) -> Result<String, String> {
    let program = folders
        .squire
        .join(FOLDER_OF_THE_INSTALLED_PROGRAM)
        .join(format!("squire{PROGRAM_ENDING}"));
    let running = std::env::current_exe()
        .map_err(|error| format!("squire cannot find its own program: {error}"))?;
    if running != program {
        put_a_copy_in_place(&running, &program)?;
    }
    let login_entry = start_at_login(
        &program,
        &["sessions", "start"],
        &folders.squire.join(LOG_OF_THE_START_AT_LOGIN),
    )?;
    Ok(format!(
        "the kept chats start at each login\nprogram: {}\nlogin entry: {}",
        program.display(),
        login_entry.display()
    ))
}

fn start_a_stopped_chat(known: &[ChatClaudeKnows], chat: &KeptChat) -> Result<(), String> {
    let chat_id_now = known
        .iter()
        .find(|found| found.background_id.as_deref() == Some(&chat.background_id))
        .map_or(chat.chat_id.as_str(), |found| found.chat_id.as_str());
    if is_open_in_a_window(known, chat_id_now) {
        return Err("it is open in a window".to_owned());
    }
    let answer = answer_of(
        claude_command()
            .current_dir(&chat.folder)
            .args(["respawn", &chat.background_id]),
    )?;
    wait_until_a_chat_runs(|found| found.background_id.as_deref() == Some(&chat.background_id))?
        .map(|_| ())
        .ok_or_else(|| format!("Claude Code did not start it: {}", answer.trim()))
}

fn runs(known: &[ChatClaudeKnows], chat: &KeptChat) -> bool {
    known
        .iter()
        .any(|found| found.runs && found.background_id.as_deref() == Some(&chat.background_id))
}

fn is_open_in_a_window(known: &[ChatClaudeKnows], chat_id: &str) -> bool {
    known
        .iter()
        .any(|chat| chat.runs && chat.background_id.is_none() && chat.chat_id == chat_id)
}

fn wait_until_a_chat_runs(
    is_the_chat: impl Fn(&ChatClaudeKnows) -> bool,
) -> Result<Option<ChatClaudeKnows>, String> {
    let asked = Instant::now();
    loop {
        let running = chats_claude_knows()?
            .into_iter()
            .find(|chat| chat.runs && chat.background_id.is_some() && is_the_chat(chat));
        if running.is_some() || asked.elapsed() > LONGEST_WAIT_FOR_A_CHAT_TO_RUN {
            return Ok(running);
        }
        sleep(PAUSE_BETWEEN_LOOKS);
    }
}

fn chats_claude_knows() -> Result<Vec<ChatClaudeKnows>, String> {
    let answer = answer_of(claude_command().args(["agents", "--json", "--all"]))?;
    let chats: Vec<Value> = serde_json::from_str(&answer)
        .map_err(|error| format!("the answer of claude agents cannot be read: {error}"))?;
    Ok(chats
        .iter()
        .filter_map(|chat| {
            Some(ChatClaudeKnows {
                chat_id: chat.get("sessionId")?.as_str()?.to_owned(),
                background_id: chat.get("id").and_then(Value::as_str).map(str::to_owned),
                runs: chat.get("pid").is_some_and(Value::is_u64),
            })
        })
        .collect())
}

fn answer_of(claude: &mut Command) -> Result<String, String> {
    let output = claude
        .output()
        .map_err(|error| format!("claude cannot be started: {error}"))?;
    let answer = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(answer);
    }
    let complaint = String::from_utf8_lossy(&output.stderr);
    Err(format!("{} {}", answer.trim(), complaint.trim())
        .trim()
        .to_owned())
}

fn project_folder_of_the_chat(claude_folder: &Path, chat_id: &str) -> Result<PathBuf, String> {
    let projects = claude_folder.join("projects");
    fs::read_dir(&projects)
        .map_err(|error| format!("{} cannot be read: {error}", projects.display()))?
        .filter_map(Result::ok)
        .map(|project| project.path())
        .find(|project| project.join(format!("{chat_id}.jsonl")).is_file())
        .ok_or_else(|| format!("no chat {chat_id} is saved under {}", projects.display()))
}

fn kept_chats(folders: &SquireFolders) -> Result<Vec<KeptChat>, String> {
    let list = folders.squire.join(LIST_OF_KEPT_CHATS);
    if !list.exists() {
        return Ok(Vec::new());
    }
    let cannot_be_read = |why: String| format!("{} cannot be read: {why}", list.display());
    let text = fs::read_to_string(&list).map_err(|error| cannot_be_read(error.to_string()))?;
    let chats: Vec<Value> =
        serde_json::from_str(&text).map_err(|error| cannot_be_read(error.to_string()))?;
    chats
        .iter()
        .map(|chat| {
            let text_of = |key: &str| {
                chat.get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| cannot_be_read(format!("a chat has no {key}")))
            };
            Ok(KeptChat {
                name: text_of("name")?,
                chat_id: text_of("chat_id")?,
                background_id: text_of("background_id")?,
                folder: PathBuf::from(text_of("folder")?),
                why_the_last_start_failed: text_of("why_the_last_start_failed").ok(),
            })
        })
        .collect()
}

fn write_kept_chats(folders: &SquireFolders, kept: &[KeptChat]) -> Result<(), String> {
    let list = folders.squire.join(LIST_OF_KEPT_CHATS);
    let chats: Vec<Value> = kept
        .iter()
        .map(|chat| {
            json!({
                "name": chat.name,
                "chat_id": chat.chat_id,
                "background_id": chat.background_id,
                "folder": chat.folder,
                "why_the_last_start_failed": chat.why_the_last_start_failed,
            })
        })
        .collect();
    let being_written = list.with_extension("json.new");
    fs::create_dir_all(&folders.squire)
        .and_then(|()| fs::write(&being_written, format!("{:#}\n", Value::from(chats))))
        .and_then(|()| fs::rename(&being_written, &list))
        .map_err(|error| format!("{} cannot be written: {error}", list.display()))
}

fn put_a_copy_in_place(running: &Path, program: &Path) -> Result<(), String> {
    let being_copied = program.with_extension("new");
    fs::create_dir_all(program.parent().unwrap_or(program))
        .and_then(|()| fs::copy(running, &being_copied))
        .and_then(|_| fs::rename(&being_copied, program))
        .map_err(|error| format!("{} cannot be written: {error}", program.display()))
}
