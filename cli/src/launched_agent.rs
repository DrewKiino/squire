use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::run_cost::list_price_usd_of_a_finished_run;
use crate::tool_hooks::tool_hooks_a_session_in_this_folder_runs;

pub struct Kind {
    pub asked_for_as: &'static str,
    pub what_it_does: &'static str,
    instructions: Instructions,
    tools: &'static [&'static str],
    runs_the_tool_hooks_of_a_session: bool,
    takes_more_messages: bool,
    stopped_when_still_running_after: Option<Duration>,
}

enum Instructions {
    OfTheAgentBuiltIntoClaudeUnderTheKindsName,
    HeldInSquire(&'static str),
    OfAPlainClaudeRun,
}

pub struct ReportOfAnAgent {
    pub report: String,
    pub id_that_sends_it_another_message: Option<String>,
}

pub const KINDS_SQUIRE_LAUNCHES: [Kind; 3] = [
    Kind {
        asked_for_as: "Explore",
        what_it_does: "searches and reads code",
        instructions: Instructions::OfTheAgentBuiltIntoClaudeUnderTheKindsName,
        tools: &["Bash", "Read", "Grep", "Glob"],
        runs_the_tool_hooks_of_a_session: false,
        takes_more_messages: false,
        stopped_when_still_running_after: Some(Duration::from_secs(3600)),
    },
    Kind {
        asked_for_as: "reviewer",
        what_it_does: "reviews or challenges a code change from the task handed to it, reading code with git and the shell",
        instructions: Instructions::HeldInSquire(
            "You review a code change for the Lead Agent. Everything you need is in your task: the commits, the clone, the items and the bar. Read code with git show at the named commits. Write only the result file your task names. Never write code comments or em dashes.",
        ),
        tools: &["Bash", "Read"],
        runs_the_tool_hooks_of_a_session: false,
        takes_more_messages: false,
        stopped_when_still_running_after: Some(Duration::from_secs(3600)),
    },
    Kind {
        asked_for_as: "general-purpose",
        what_it_does: "does a job that changes files, such as writing code and running builds, with Bash, Read, Edit, Write, Grep and Glob and nothing else: no MCP tools, no skills, no web and no agents of its own. Each launch of one returns an id, and a later call that passes that id as continue_agent sends the same agent another message with everything it read and did still in view",
        instructions: Instructions::OfAPlainClaudeRun,
        tools: &["Bash", "Read", "Edit", "Write", "Grep", "Glob"],
        runs_the_tool_hooks_of_a_session: true,
        takes_more_messages: true,
        stopped_when_still_running_after: None,
    },
];

pub const INPUT_THAT_NAMES_AN_EARLIER_AGENT: &str = "continue_agent";

const HOW_EVERY_AGENT_WORKS: &str = "\n\nHow to work: make every independent tool call in the same turn. Send all the searches you can think of together, then all the reads together, never one call per turn.\n";
const MODEL_EVERY_AGENT_RUNS_ON: &str = "claude-opus-5-5";
const EFFORT_EVERY_AGENT_RUNS_AT: &str = "high";
const NO_MCP_SERVERS: &str = "{\"mcpServers\":{}}";
const NO_MCP_SERVERS_FILE: &str = "no-mcp-servers.json";
const OWN_INSTRUCTIONS_FILE: &str = "own-instructions.json";
const TOOL_HOOKS_FILE: &str = "tool-hooks.json";
const WHAT_WAS_ASKED_FILE: &str = "asked.json";
const LATER_MESSAGE_FOLDER_PREFIX: &str = "message-";
const NUMBER_OF_THE_FIRST_LATER_MESSAGE: usize = 2;
const TIME_BETWEEN_LOOKS_AT_AN_AGENT: Duration = Duration::from_millis(500);

static AGENTS_WORKING_ON_A_MESSAGE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

enum Message {
    First,
    Later,
}

struct MessageToAnAgent<'asked> {
    which: Message,
    text: &'asked str,
    agent_id: String,
    folder_of_its_record: PathBuf,
    folder_the_agent_runs_in: PathBuf,
}

pub fn report_of_a_launched_agent(
    runs_folder: &Path,
    arguments: &Value,
) -> Result<ReportOfAnAgent, String> {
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
    let text = arguments
        .get("prompt")
        .and_then(Value::as_str)
        .ok_or("launch_agent needs a prompt")?;
    let message = match arguments.get(INPUT_THAT_NAMES_AN_EARLIER_AGENT) {
        None | Some(Value::Null) => {
            let agent_id = new_session_id()?;
            MessageToAnAgent {
                which: Message::First,
                text,
                folder_of_its_record: runs_folder.join(&agent_id),
                folder_the_agent_runs_in: std::env::current_dir()
                    .map_err(|error| error.to_string())?,
                agent_id,
            }
        }
        Some(earlier_agent) => {
            let agent_id = earlier_agent.as_str().ok_or_else(|| {
                format!("{INPUT_THAT_NAMES_AN_EARLIER_AGENT} is the id an earlier launch returned")
            })?;
            later_message_to(runs_folder, agent_id, kind, text)?
        }
    };
    let _working_until_this_returns = OneMessageAtATime::taken_for(&message.agent_id)?;
    fs::create_dir_all(&message.folder_of_its_record).map_err(|error| {
        format!(
            "{} cannot be made: {error}",
            message.folder_of_its_record.display()
        )
    })?;
    fs::write(
        message.folder_of_its_record.join(WHAT_WAS_ASKED_FILE),
        json!({"asked": arguments, "launched_from": message.folder_the_agent_runs_in}).to_string(),
    )
    .map_err(|error| format!("{WHAT_WAS_ASKED_FILE} cannot be written: {error}"))?;
    let report = report_after_the_agent_worked_on(kind, &message)?;
    Ok(ReportOfAnAgent {
        report,
        id_that_sends_it_another_message: kind
            .takes_more_messages
            .then(|| message.agent_id.clone()),
    })
}

fn later_message_to<'asked>(
    runs_folder: &Path,
    agent_id: &str,
    kind_asked_for: &Kind,
    text: &'asked str,
) -> Result<MessageToAnAgent<'asked>, String> {
    let no_such_agent = || format!("squire launched no agent with the id {agent_id}");
    let is_shaped_like_an_id_squire_makes = !agent_id.is_empty()
        && agent_id
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-');
    if !is_shaped_like_an_id_squire_makes {
        return Err(no_such_agent());
    }
    let folder_of_the_agent = runs_folder.join(agent_id);
    let first_asked: Value = fs::read_to_string(folder_of_the_agent.join(WHAT_WAS_ASKED_FILE))
        .ok()
        .and_then(|first_asked| serde_json::from_str(&first_asked).ok())
        .ok_or_else(no_such_agent)?;
    let kind_of_the_agent = first_asked
        .pointer("/asked/subagent_type")
        .and_then(Value::as_str)
        .ok_or_else(no_such_agent)?;
    if kind_of_the_agent != kind_asked_for.asked_for_as {
        return Err(format!(
            "the agent {agent_id} was launched with subagent_type {kind_of_the_agent}, not {}",
            kind_asked_for.asked_for_as
        ));
    }
    if !kind_asked_for.takes_more_messages {
        return Err(format!(
            "an agent launched with subagent_type {kind_of_the_agent} takes one message only, so launch a new one"
        ));
    }
    let folder_the_agent_runs_in = first_asked
        .get("launched_from")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(no_such_agent)?;
    let later_messages_so_far = fs::read_dir(&folder_of_the_agent)
        .map_err(|error| {
            format!(
                "{} cannot be listed: {error}",
                folder_of_the_agent.display()
            )
        })?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(LATER_MESSAGE_FOLDER_PREFIX)
        })
        .count();
    Ok(MessageToAnAgent {
        which: Message::Later,
        text,
        agent_id: agent_id.to_owned(),
        folder_of_its_record: folder_of_the_agent.join(format!(
            "{LATER_MESSAGE_FOLDER_PREFIX}{}",
            NUMBER_OF_THE_FIRST_LATER_MESSAGE + later_messages_so_far
        )),
        folder_the_agent_runs_in,
    })
}

fn report_after_the_agent_worked_on(
    kind: &Kind,
    message: &MessageToAnAgent,
) -> Result<String, String> {
    let record = &message.folder_of_its_record;
    let written = |name: &str, text: &str| {
        fs::write(record.join(name), text)
            .map_err(|error| format!("{name} cannot be written: {error}"))
    };
    written(NO_MCP_SERVERS_FILE, NO_MCP_SERVERS)?;
    let report_file =
        fs::File::create(record.join("result.json")).map_err(|error| error.to_string())?;
    let errors_file =
        fs::File::create(record.join("stderr.txt")).map_err(|error| error.to_string())?;
    let mut claude = Command::new("claude");
    claude.arg("-p");
    match message.which {
        Message::First => claude
            .arg(format!("{}{HOW_EVERY_AGENT_WORKS}", message.text))
            .args(["--session-id", &message.agent_id]),
        Message::Later => claude
            .arg(message.text)
            .args(["--resume", &message.agent_id]),
    };
    match kind.instructions {
        Instructions::OfTheAgentBuiltIntoClaudeUnderTheKindsName => {
            claude.args(["--agent", kind.asked_for_as]);
        }
        Instructions::HeldInSquire(instructions) => {
            let name = kind.asked_for_as;
            written(
                OWN_INSTRUCTIONS_FILE,
                &json!({name: {"description": kind.what_it_does, "prompt": instructions}})
                    .to_string(),
            )?;
            claude
                .arg("--agents")
                .arg(record.join(OWN_INSTRUCTIONS_FILE))
                .args(["--agent", name]);
        }
        Instructions::OfAPlainClaudeRun => {}
    }
    if kind.runs_the_tool_hooks_of_a_session {
        written(
            TOOL_HOOKS_FILE,
            &tool_hooks_a_session_in_this_folder_runs(&message.folder_the_agent_runs_in)?
                .to_string(),
        )?;
        claude.arg("--settings").arg(record.join(TOOL_HOOKS_FILE));
    }
    claude
        .args(["--model", MODEL_EVERY_AGENT_RUNS_ON])
        .args(["--effort", EFFORT_EVERY_AGENT_RUNS_AT])
        .args(["--setting-sources", "", "--strict-mcp-config"])
        .arg("--mcp-config")
        .arg(record.join(NO_MCP_SERVERS_FILE))
        .args(["--tools", &kind.tools.join(",")])
        .args(["--allowedTools", &kind.tools.join(" ")])
        .args(["--output-format", "json"])
        .current_dir(&message.folder_the_agent_runs_in)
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
        if let Some(longest_run) = kind.stopped_when_still_running_after {
            if started.elapsed() > longest_run {
                let _ = agent.kill();
                let _ = agent.wait();
                return Err(format!(
                    "the agent was stopped after {} seconds",
                    longest_run.as_secs()
                ));
            }
        }
        thread::sleep(TIME_BETWEEN_LOOKS_AT_AN_AGENT);
    };
    let cost = match list_price_usd_of_a_finished_run(&message.agent_id) {
        Ok(list_price_usd) => json!({"list_price_usd": list_price_usd}),
        Err(why_not) => json!({"not_recorded": why_not}),
    };
    written(
        "cost.json",
        &json!({"seconds": started.elapsed().as_secs(), "cost": cost}).to_string(),
    )?;
    let outcome_text =
        fs::read_to_string(record.join("result.json")).map_err(|error| error.to_string())?;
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

struct OneMessageAtATime {
    agent_id: String,
}

impl OneMessageAtATime {
    fn taken_for(agent_id: &str) -> Result<Self, String> {
        let is_free = AGENTS_WORKING_ON_A_MESSAGE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(agent_id.to_owned());
        if !is_free {
            return Err(format!(
                "the agent {agent_id} is still working on an earlier message, so send this one after that call returns"
            ));
        }
        Ok(Self {
            agent_id: agent_id.to_owned(),
        })
    }
}

impl Drop for OneMessageAtATime {
    fn drop(&mut self) {
        AGENTS_WORKING_ON_A_MESSAGE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.agent_id);
    }
}

fn new_session_id() -> Result<String, String> {
    let made = Command::new("uuidgen")
        .output()
        .map_err(|error| format!("uuidgen cannot be run: {error}"))?;
    Ok(String::from_utf8_lossy(&made.stdout).trim().to_lowercase())
}
