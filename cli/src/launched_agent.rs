use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::run_cost::list_price_usd_of_a_finished_run;

const HOW_A_READER_WORKS: &str = "\n\nHow to work: make every independent tool call in the same turn. Send all the searches you can think of together, then all the reads together, never one call per turn.\n";
pub const KIND_THAT_GETS_A_READER: &str = "Explore";
const READER_MODEL: &str = "claude-opus-5-5";
const READER_EFFORT: &str = "high";
const READER_TOOLS: &str = "Bash,Read,Grep,Glob";
const READER_TOOLS_ALLOWED: &str = "Bash Read Grep Glob";
const NO_MCP_SERVERS: &str = "{\"mcpServers\":{}}";
const NO_MCP_SERVERS_FILE: &str = "no-mcp-servers.json";
const LONGEST_A_READER_MAY_RUN: Duration = Duration::from_secs(900);
const TIME_BETWEEN_LOOKS_AT_A_READER: Duration = Duration::from_millis(500);

pub fn report_of_a_launched_agent(runs_folder: &Path, arguments: &Value) -> Result<String, String> {
    match arguments.get("subagent_type").and_then(Value::as_str) {
        Some(KIND_THAT_GETS_A_READER) => report_of_a_launched_reader(runs_folder, arguments),
        Some(another_kind) => Err(format!(
            "squire launches {KIND_THAT_GETS_A_READER} agents only so far, and {another_kind} is not one of them"
        )),
        None => Err(format!(
            "launch_agent needs a subagent_type, and {KIND_THAT_GETS_A_READER} is the only one squire launches so far"
        )),
    }
}

fn report_of_a_launched_reader(runs_folder: &Path, arguments: &Value) -> Result<String, String> {
    let brief = arguments
        .get("prompt")
        .and_then(Value::as_str)
        .ok_or("launch_agent needs a prompt")?;
    let session_id = new_session_id()?;
    let run_folder = runs_folder.join(&session_id);
    fs::create_dir_all(&run_folder)
        .map_err(|error| format!("{} cannot be made: {error}", run_folder.display()))?;
    let written = |name: &str, text: &str| {
        fs::write(run_folder.join(name), text)
            .map_err(|error| format!("{name} cannot be written: {error}"))
    };
    let launched_from = std::env::current_dir().map_err(|error| error.to_string())?;
    written(
        "asked.json",
        &json!({"asked": arguments, "launched_from": launched_from}).to_string(),
    )?;
    written(NO_MCP_SERVERS_FILE, NO_MCP_SERVERS)?;
    let no_mcp_servers_file = run_folder.join(NO_MCP_SERVERS_FILE);
    let report_file =
        fs::File::create(run_folder.join("result.json")).map_err(|error| error.to_string())?;
    let errors_file =
        fs::File::create(run_folder.join("stderr.txt")).map_err(|error| error.to_string())?;
    let started = Instant::now();
    let mut reader = Command::new("claude")
        .arg("-p")
        .arg(format!("{brief}{HOW_A_READER_WORKS}"))
        .args(["--agent", KIND_THAT_GETS_A_READER])
        .args(["--model", READER_MODEL, "--effort", READER_EFFORT])
        .args([
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--mcp-config",
        ])
        .arg(&no_mcp_servers_file)
        .args([
            "--tools",
            READER_TOOLS,
            "--allowedTools",
            READER_TOOLS_ALLOWED,
        ])
        .args(["--session-id", &session_id, "--output-format", "json"])
        .current_dir(&launched_from)
        .stdin(Stdio::null())
        .stdout(report_file)
        .stderr(errors_file)
        .spawn()
        .map_err(|error| format!("claude cannot be started: {error}"))?;
    let ended = loop {
        if let Some(ended) = reader.try_wait().map_err(|error| error.to_string())? {
            break ended;
        }
        if started.elapsed() > LONGEST_A_READER_MAY_RUN {
            let _ = reader.kill();
            let _ = reader.wait();
            return Err(format!(
                "the agent was stopped after {} seconds",
                LONGEST_A_READER_MAY_RUN.as_secs()
            ));
        }
        thread::sleep(TIME_BETWEEN_LOOKS_AT_A_READER);
    };
    let cost = match list_price_usd_of_a_finished_run(&session_id) {
        Ok(list_price_usd) => json!({"list_price_usd": list_price_usd}),
        Err(why_not) => json!({"not_recorded": why_not}),
    };
    written(
        "cost.json",
        &json!({"seconds": started.elapsed().as_secs(), "cost": cost}).to_string(),
    )?;
    let outcome_text =
        fs::read_to_string(run_folder.join("result.json")).map_err(|error| error.to_string())?;
    let outcome: Value = serde_json::from_str(&outcome_text)
        .map_err(|_| format!("the agent ended with {ended} and no readable result"))?;
    let report = outcome.get("result").and_then(Value::as_str).unwrap_or("");
    let failed = outcome
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || report.is_empty();
    if failed {
        return Err(format!(
            "the agent ended with {ended} and reported an error: {report}"
        ));
    }
    Ok(report.to_owned())
}

fn new_session_id() -> Result<String, String> {
    let made = Command::new("uuidgen")
        .output()
        .map_err(|error| format!("uuidgen cannot be run: {error}"))?;
    Ok(String::from_utf8_lossy(&made.stdout).trim().to_lowercase())
}
