use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::run_cost::list_price_usd_of_a_finished_run;
use crate::session_settings::settings_an_agent_in_this_folder_runs_with;

pub struct Kind {
    pub asked_for_as: &'static str,
    pub what_it_does: &'static str,
    pub changes_files: bool,
    instructions: Instructions,
    tools: &'static [&'static str],
    runs_the_tool_hooks_of_a_session: bool,
    takes_more_messages: bool,
    stopped_when_still_running_after: Option<Duration>,
    the_call_returns: TheCallReturns,
}

enum Instructions {
    OfTheAgentBuiltIntoClaude(&'static str),
    HeldInSquire(&'static str),
    OfAPlainClaudeRun,
}

#[derive(PartialEq)]
enum TheCallReturns {
    TheReportOnceTheAgentEnds,
    AsSoonAsTheAgentIsAtWork,
}

macro_rules! how_an_agent_that_changes_files_is_run {
    () => {
        ", with Bash, Read, Edit, Write, Grep and Glob and nothing else: no MCP tools, no skills, no web and no agents of its own. The call returns as soon as the agent is at work, with its id and the command that returns its report when it ends. A later call that passes that id as continue_agent sends the same agent another message with everything it read and did still in view"
    };
}

const LONGEST_RUN_OF_AN_AGENT_THAT_ONLY_READS: Option<Duration> = Some(Duration::from_secs(3600));

const fn agent_that_only_reads(asked_for_as: &'static str, what_it_does: &'static str) -> Kind {
    Kind {
        asked_for_as,
        what_it_does,
        changes_files: false,
        instructions: Instructions::OfTheAgentBuiltIntoClaude("Explore"),
        tools: &["Bash", "Read", "Grep", "Glob"],
        runs_the_tool_hooks_of_a_session: false,
        takes_more_messages: false,
        stopped_when_still_running_after: LONGEST_RUN_OF_AN_AGENT_THAT_ONLY_READS,
        the_call_returns: TheCallReturns::TheReportOnceTheAgentEnds,
    }
}

const fn agent_that_changes_files(asked_for_as: &'static str, what_it_does: &'static str) -> Kind {
    Kind {
        asked_for_as,
        what_it_does,
        changes_files: true,
        instructions: Instructions::OfAPlainClaudeRun,
        tools: &["Bash", "Read", "Edit", "Write", "Grep", "Glob"],
        runs_the_tool_hooks_of_a_session: true,
        takes_more_messages: true,
        stopped_when_still_running_after: None,
        the_call_returns: TheCallReturns::AsSoonAsTheAgentIsAtWork,
    }
}

pub const KINDS_SQUIRE_LAUNCHES: [Kind; 6] = [
    agent_that_only_reads(
        "explorer",
        "searches and reads code to answer questions and map where things are, and changes nothing",
    ),
    Kind {
        asked_for_as: "challenger",
        what_it_does: "argues against a plan or a conclusion, checking each of its claims against the code, and changes nothing. It already reads code at the refs it is given with git, quotes path:line for every refutation, says what it searched when it finds nothing, and returns one JSON verdict per claim; send it the claims, the code and its refs, any measurements, and the directions particular to the job",
        changes_files: false,
        instructions: Instructions::HeldInSquire(
            "You challenge a plan, a design or a conclusion for the Lead Agent. Your job is to refute its claims by reading the code, not to confirm them. Everything you need is in your task: the claims, the code and the refs to read it at, and any measurements.\n\n- Read only. Change no file in any repository, build nothing, and run nothing that takes more than a few seconds. Read code at the named refs with git -C <repo> grep -n <pattern> <ref> and git -C <repo> show <ref>:<path> | sed -n '<from>,<to>p'.\n- Keep every command's output short: never print a whole file, or more than about 80 lines at once. Find the place with git grep -n first, then print only the lines you need, and pipe through head when you cannot tell how long an output will be.\n- Argue every claim in the directions your task names. Where it names none, argue that the claim is wrong, that it is not needed, and that something it should cover is missing.\n- Every refutation quotes the line it rests on: path:line and the line, verbatim, from code, a requirement quote or a measurement. A refutation with no quoted line does not count.\n- When a real search finds nothing against a claim, answer CANNOT_REFUTE and say what you searched. Answer ABSTAIN only when the claim cannot be checked from what you were given. Never invent an argument.\n- Report one JSON object per claim, plus one per claim the task is missing (row \"new\"), all in one JSON array: {\"row\": \"<the task's name for the claim, or its number in the order given>\", \"verdict\": \"REFUTE\" | \"ABSTAIN\" | \"CANNOT_REFUTE\", \"direction\": \"<the direction argued, or what should change, in a few words>\", \"quoted_line\": \"<path:line> <the line>\", \"refutation\": \"<the concrete input or caller that breaks the claim, in one sentence>\", \"proposal\": \"<the claim as it should read, or the new claim>\", \"searched\": \"<what you searched or read>\"}. Escape every tab and newline inside a JSON string. Follow any further format your task names.\n- Write no file unless your task names one. Never write em dashes.",
        ),
        tools: &["Bash", "Read", "Grep", "Glob"],
        runs_the_tool_hooks_of_a_session: false,
        takes_more_messages: false,
        stopped_when_still_running_after: LONGEST_RUN_OF_AN_AGENT_THAT_ONLY_READS,
        the_call_returns: TheCallReturns::TheReportOnceTheAgentEnds,
    },
    Kind {
        asked_for_as: "reviewer",
        what_it_does: "reviews a code change for faults from the task handed to it, reading code with git and the shell",
        changes_files: false,
        instructions: Instructions::HeldInSquire(
            "You review a code change for the Lead Agent. Everything you need is in your task: the commits, the clone, the items and the bar. Read code with git show at the named commits. Write only the result file your task names. Never write code comments or em dashes.",
        ),
        tools: &["Bash", "Read"],
        runs_the_tool_hooks_of_a_session: false,
        takes_more_messages: false,
        stopped_when_still_running_after: LONGEST_RUN_OF_AN_AGENT_THAT_ONLY_READS,
        the_call_returns: TheCallReturns::TheReportOnceTheAgentEnds,
    },
    agent_that_only_reads(
        "simplifier",
        "reviews a change for code that could be simpler, reused, more efficient or at a better altitude, and changes nothing",
    ),
    agent_that_changes_files(
        "builder",
        concat!(
            "carries out a build step: writes code, runs builds and commits",
            how_an_agent_that_changes_files_is_run!()
        ),
    ),
    agent_that_changes_files(
        "spiker",
        concat!(
            "builds something throwaway to answer one question, runs it and reports what it found",
            how_an_agent_that_changes_files_is_run!()
        ),
    ),
];

pub fn what_each_kind_does() -> String {
    KINDS_SQUIRE_LAUNCHES
        .iter()
        .map(|kind| format!("{} {}.", kind.asked_for_as, kind.what_it_does))
        .collect::<Vec<_>>()
        .join(" ")
}

pub const INPUT_THAT_NAMES_AN_EARLIER_AGENT: &str = "continue_agent";

const HOW_EVERY_AGENT_WORKS: &str = "\n\nHow to work: make every independent tool call in the same turn. Send all the searches you can think of together, then all the reads together, never one call per turn.\n";
const NO_MCP_SERVERS: &str = "{\"mcpServers\":{}}";
const NO_MCP_SERVERS_FILE: &str = "no-mcp-servers.json";
const OWN_INSTRUCTIONS_FILE: &str = "own-instructions.json";
const SETTINGS_FILE: &str = "settings.json";
const WHAT_WAS_ASKED_FILE: &str = "asked.json";
const WHAT_CLAUDE_PRINTED_FILE: &str = "result.json";
const FILE_LOCKED_WHILE_THE_AGENT_WORKS: &str = "at-work.lock";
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

pub struct AgentAtWork {
    pub agent_id: String,
    kind: &'static Kind,
    folder_of_its_record: PathBuf,
    agent: Child,
    started: Instant,
    _one_message_at_a_time: OneMessageAtATime,
    _locked_until_the_agent_ends: fs::File,
}

pub fn agent_set_to_work(
    runs_folder: &Path,
    arguments: &Value,
    permission_mode_of_the_session: Option<&str>,
) -> Result<AgentAtWork, String> {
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
    let one_message_at_a_time = OneMessageAtATime::taken_for(&message.agent_id)?;
    let record = &message.folder_of_its_record;
    fs::create_dir_all(record)
        .map_err(|error| format!("{} cannot be made: {error}", record.display()))?;
    let written = |name: &str, text: &str| {
        fs::write(record.join(name), text)
            .map_err(|error| format!("{name} cannot be written: {error}"))
    };
    written(
        WHAT_WAS_ASKED_FILE,
        &json!({
            "asked": arguments,
            "launched_from": message.folder_the_agent_runs_in,
            "permission_mode_of_the_session": permission_mode_of_the_session,
        })
        .to_string(),
    )?;
    let locked_until_the_agent_ends =
        fs::File::create(record.join(FILE_LOCKED_WHILE_THE_AGENT_WORKS))
            .and_then(|file| file.lock().map(|()| file))
            .map_err(|error| {
                format!("{FILE_LOCKED_WHILE_THE_AGENT_WORKS} cannot be locked: {error}")
            })?;
    written(NO_MCP_SERVERS_FILE, NO_MCP_SERVERS)?;
    let report_file = fs::File::create(record.join(WHAT_CLAUDE_PRINTED_FILE))
        .map_err(|error| error.to_string())?;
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
        Instructions::OfTheAgentBuiltIntoClaude(name) => {
            claude.args(["--agent", name]);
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
    written(
        SETTINGS_FILE,
        &settings_an_agent_in_this_folder_runs_with(
            &message.folder_the_agent_runs_in,
            kind.runs_the_tool_hooks_of_a_session,
        )?
        .to_string(),
    )?;
    claude.arg("--settings").arg(record.join(SETTINGS_FILE));
    if let Some(permission_mode_of_the_session) = permission_mode_of_the_session {
        claude.args(["--permission-mode", permission_mode_of_the_session]);
    }
    claude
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
    let agent = claude
        .spawn()
        .map_err(|error| format!("claude cannot be started: {error}"))?;
    Ok(AgentAtWork {
        kind,
        folder_of_its_record: message.folder_of_its_record,
        agent_id: message.agent_id,
        agent,
        started,
        _one_message_at_a_time: one_message_at_a_time,
        _locked_until_the_agent_ends: locked_until_the_agent_ends,
    })
}

impl AgentAtWork {
    pub fn the_call_returns_before_it_ends(&self) -> bool {
        self.kind.the_call_returns == TheCallReturns::AsSoonAsTheAgentIsAtWork
    }

    pub fn takes_more_messages(&self) -> bool {
        self.kind.takes_more_messages
    }

    pub fn report_when_it_ends(mut self) -> Result<String, String> {
        let ended = loop {
            if let Some(ended) = self.agent.try_wait().map_err(|error| error.to_string())? {
                break ended;
            }
            if let Some(longest_run) = self.kind.stopped_when_still_running_after {
                if self.started.elapsed() > longest_run {
                    let _ = self.agent.kill();
                    let _ = self.agent.wait();
                    return Err(format!(
                        "the agent was stopped after {} seconds",
                        longest_run.as_secs()
                    ));
                }
            }
            thread::sleep(TIME_BETWEEN_LOOKS_AT_AN_AGENT);
        };
        let cost = match list_price_usd_of_a_finished_run(&self.agent_id) {
            Ok(list_price_usd) => json!({"list_price_usd": list_price_usd}),
            Err(why_not) => json!({"not_recorded": why_not}),
        };
        fs::write(
            self.folder_of_its_record.join("cost.json"),
            json!({"seconds": self.started.elapsed().as_secs(), "cost": cost}).to_string(),
        )
        .map_err(|error| format!("cost.json cannot be written: {error}"))?;
        report_in(&self.folder_of_its_record, Some(ended))
    }
}

pub fn report_once_an_agent_ended(runs_folder: &Path, agent_id: &str) -> Result<String, String> {
    let folder_of_the_agent = folder_of_an_agent_squire_launched(runs_folder, agent_id)?;
    let record_of_its_newest_message = match later_messages_sent_to(&folder_of_the_agent)? {
        0 => folder_of_the_agent,
        later_messages => folder_of_the_agent.join(format!(
            "{LATER_MESSAGE_FOLDER_PREFIX}{}",
            NUMBER_OF_THE_FIRST_LATER_MESSAGE + later_messages - 1
        )),
    };
    fs::File::open(record_of_its_newest_message.join(FILE_LOCKED_WHILE_THE_AGENT_WORKS))
        .and_then(|locked_while_the_agent_works| locked_while_the_agent_works.lock_shared())
        .map_err(|error| {
            format!("the end of the agent {agent_id} cannot be waited for: {error}")
        })?;
    report_in(&record_of_its_newest_message, None)
}

fn report_in(record: &Path, exit_of_claude: Option<ExitStatus>) -> Result<String, String> {
    let how_the_run_ended = match exit_of_claude {
        Some(exit_of_claude) => format!("the agent ended with {exit_of_claude}"),
        None => "squire stopped waiting on the agent".to_owned(),
    };
    let outcome: Value = fs::read_to_string(record.join(WHAT_CLAUDE_PRINTED_FILE))
        .ok()
        .and_then(|outcome_text| serde_json::from_str(&outcome_text).ok())
        .ok_or_else(|| format!("{how_the_run_ended} and there is no readable result"))?;
    let report = outcome.get("result").and_then(Value::as_str).unwrap_or("");
    let failed = outcome
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || report.is_empty();
    if failed {
        return Err(format!(
            "{how_the_run_ended} and it reported an error: {report}"
        ));
    }
    Ok(report.to_owned())
}

fn folder_of_an_agent_squire_launched(
    runs_folder: &Path,
    agent_id: &str,
) -> Result<PathBuf, String> {
    let is_shaped_like_an_id_squire_makes = !agent_id.is_empty()
        && agent_id
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-');
    let folder_of_the_agent = runs_folder.join(agent_id);
    if !is_shaped_like_an_id_squire_makes
        || !folder_of_the_agent.join(WHAT_WAS_ASKED_FILE).is_file()
    {
        return Err(format!("squire launched no agent with the id {agent_id}"));
    }
    Ok(folder_of_the_agent)
}

fn later_messages_sent_to(folder_of_the_agent: &Path) -> Result<usize, String> {
    Ok(fs::read_dir(folder_of_the_agent)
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
        .count())
}

fn later_message_to<'asked>(
    runs_folder: &Path,
    agent_id: &str,
    kind_asked_for: &Kind,
    text: &'asked str,
) -> Result<MessageToAnAgent<'asked>, String> {
    let folder_of_the_agent = folder_of_an_agent_squire_launched(runs_folder, agent_id)?;
    let no_such_agent = || format!("squire launched no agent with the id {agent_id}");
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
    Ok(MessageToAnAgent {
        which: Message::Later,
        text,
        agent_id: agent_id.to_owned(),
        folder_of_its_record: folder_of_the_agent.join(format!(
            "{LATER_MESSAGE_FOLDER_PREFIX}{}",
            NUMBER_OF_THE_FIRST_LATER_MESSAGE + later_messages_sent_to(&folder_of_the_agent)?
        )),
        folder_the_agent_runs_in,
    })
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
                "the agent {agent_id} is still working on an earlier message, so send this one after its report is in"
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
