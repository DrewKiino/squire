use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::run_cost::list_price_usd_of_a_finished_run;

pub struct Kind {
    pub asked_for_as: &'static str,
    pub what_it_does: &'static str,
    instructions_when_not_built_into_claude: Option<&'static str>,
    tools: &'static [&'static str],
}

pub const KINDS_SQUIRE_LAUNCHES: [Kind; 2] = [
    Kind {
        asked_for_as: "Explore",
        what_it_does: "searches and reads code",
        instructions_when_not_built_into_claude: None,
        tools: &["Bash", "Read", "Grep", "Glob"],
    },
    Kind {
        asked_for_as: "reviewer",
        what_it_does: "reviews or challenges a code change from the task handed to it, reading code with git and the shell",
        instructions_when_not_built_into_claude: Some(
            "You review a code change for the Lead Agent. Everything you need is in your task: the commits, the clone, the items and the bar. Read code with git show at the named commits. Write only the result file your task names. Never write code comments or em dashes.",
        ),
        tools: &["Bash", "Read"],
    },
];

const HOW_EVERY_AGENT_WORKS: &str = "\n\nHow to work: make every independent tool call in the same turn. Send all the searches you can think of together, then all the reads together, never one call per turn.\n";
const MODEL_EVERY_AGENT_RUNS_ON: &str = "claude-opus-5-5";
const EFFORT_EVERY_AGENT_RUNS_AT: &str = "high";
const NO_MCP_SERVERS: &str = "{\"mcpServers\":{}}";
const NO_MCP_SERVERS_FILE: &str = "no-mcp-servers.json";
const OWN_INSTRUCTIONS_FILE: &str = "own-instructions.json";
const AN_AGENT_STILL_RUNNING_AFTER_THIS_IS_STOPPED: Duration = Duration::from_secs(3600);
const TIME_BETWEEN_LOOKS_AT_AN_AGENT: Duration = Duration::from_millis(500);

pub fn report_of_a_launched_agent(runs_folder: &Path, arguments: &Value) -> Result<String, String> {
    let kinds_squire_launches = KINDS_SQUIRE_LAUNCHES
        .iter()
        .map(|kind| kind.asked_for_as)
        .collect::<Vec<_>>()
        .join(", ");
    let asked_for = arguments
        .get("subagent_type")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            format!("launch_agent needs a subagent_type, one of: {kinds_squire_launches}")
        })?;
    let kind = KINDS_SQUIRE_LAUNCHES
        .iter()
        .find(|kind| kind.asked_for_as == asked_for)
        .ok_or_else(|| {
            format!(
                "squire launches these kinds so far: {kinds_squire_launches}. {asked_for} is not one of them"
            )
        })?;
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
    let report_file =
        fs::File::create(run_folder.join("result.json")).map_err(|error| error.to_string())?;
    let errors_file =
        fs::File::create(run_folder.join("stderr.txt")).map_err(|error| error.to_string())?;
    let mut claude = Command::new("claude");
    claude
        .arg("-p")
        .arg(format!("{brief}{HOW_EVERY_AGENT_WORKS}"));
    if let Some(instructions) = kind.instructions_when_not_built_into_claude {
        let name = kind.asked_for_as;
        written(
            OWN_INSTRUCTIONS_FILE,
            &json!({name: {"description": kind.what_it_does, "prompt": instructions}}).to_string(),
        )?;
        claude
            .arg("--agents")
            .arg(run_folder.join(OWN_INSTRUCTIONS_FILE));
    }
    claude
        .args(["--agent", kind.asked_for_as])
        .args(["--model", MODEL_EVERY_AGENT_RUNS_ON])
        .args(["--effort", EFFORT_EVERY_AGENT_RUNS_AT])
        .args(["--setting-sources", "", "--strict-mcp-config"])
        .arg("--mcp-config")
        .arg(run_folder.join(NO_MCP_SERVERS_FILE))
        .args(["--tools", &kind.tools.join(",")])
        .args(["--allowedTools", &kind.tools.join(" ")])
        .args(["--session-id", &session_id, "--output-format", "json"])
        .current_dir(&launched_from)
        .stdin(Stdio::null())
        .stdout(report_file)
        .stderr(errors_file);
    let started = Instant::now();
    let mut agent = claude
        .spawn()
        .map_err(|error| format!("claude cannot be started: {error}"))?;
    let ended = loop {
        if let Some(ended) = agent.try_wait().map_err(|error| error.to_string())? {
            break ended;
        }
        if started.elapsed() > AN_AGENT_STILL_RUNNING_AFTER_THIS_IS_STOPPED {
            let _ = agent.kill();
            let _ = agent.wait();
            return Err(format!(
                "the agent was stopped after {} seconds",
                AN_AGENT_STILL_RUNNING_AFTER_THIS_IS_STOPPED.as_secs()
            ));
        }
        thread::sleep(TIME_BETWEEN_LOOKS_AT_AN_AGENT);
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
