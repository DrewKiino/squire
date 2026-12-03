use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::{parent_id, CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use uuid::Uuid;

use crate::process_tree::stop_with_every_process_it_started;
use crate::run_cost::list_price_usd_of_a_finished_run;
use crate::session_settings::settings_an_agent_in_this_folder_runs_with;

pub struct Kind {
    pub asked_for_as: &'static str,
    pub what_it_does: &'static str,
    pub changes_files: bool,
    instructions: Instructions,
    tools: &'static [&'static str],
    runs_the_tool_hooks_of_a_session: bool,
}

enum Instructions {
    OfTheAgentBuiltIntoClaude(&'static str),
    HeldInSquire(&'static str),
    OfAPlainClaudeRun,
}

macro_rules! how_an_agent_that_changes_files_is_run {
    () => {
        ", with Bash, Read, Edit, Write, Grep and Glob and nothing else: no MCP tools, no skills, no web and no agents of its own"
    };
}

const fn agent_that_only_reads(asked_for_as: &'static str, what_it_does: &'static str) -> Kind {
    Kind {
        asked_for_as,
        what_it_does,
        changes_files: false,
        instructions: Instructions::OfTheAgentBuiltIntoClaude("Explore"),
        tools: &["Bash", "Read", "Grep", "Glob"],
        runs_the_tool_hooks_of_a_session: false,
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
    }
}

pub static KINDS_SQUIRE_LAUNCHES: [Kind; 6] = [
    agent_that_only_reads(
        "explorer",
        "searches and reads code to answer questions and map where things are, and changes nothing",
    ),
    Kind {
        asked_for_as: "challenger",
        what_it_does: "argues against a plan or a conclusion, checking each of its claims against the code, and changes nothing. It already reads code at the refs it is given with git, quotes path:line for every refutation, says what it searched when it finds nothing, and returns one JSON verdict per claim; send it the claims, the code and its refs, any measurements, and the directions particular to the job",
        changes_files: false,
        instructions: Instructions::HeldInSquire(
            CHALLENGER,
        ),
        tools: &["Bash", "Read", "Grep", "Glob"],
        runs_the_tool_hooks_of_a_session: false,
    },
    Kind {
        asked_for_as: "reviewer",
        what_it_does: "reviews a code change for faults from the task handed to it, reading code with git and the shell",
        changes_files: false,
        instructions: Instructions::HeldInSquire(
            REVIEWER,
        ),
        tools: &["Bash", "Read"],
        runs_the_tool_hooks_of_a_session: false,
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

impl Kind {
    fn tools_that_run_without_asking(&self) -> Vec<&'static str> {
        self.tools
            .iter()
            .copied()
            .filter(|tool| self.changes_files || *tool != "Bash")
            .collect()
    }
}

pub struct LaunchTool {
    pub name: &'static str,
    launches_kinds_that_change_files: bool,
    default_time_limit_minutes: u64,
}

pub static LAUNCH_READER: LaunchTool = LaunchTool {
    name: "launch_reader",
    launches_kinds_that_change_files: false,
    default_time_limit_minutes: 60,
};

pub static LAUNCH_WRITER: LaunchTool = LaunchTool {
    name: "launch_writer",
    launches_kinds_that_change_files: true,
    default_time_limit_minutes: 240,
};

pub static LAUNCH_TOOLS: [&LaunchTool; 2] = [&LAUNCH_READER, &LAUNCH_WRITER];

impl LaunchTool {
    pub fn named(name: &str) -> Option<&'static LaunchTool> {
        LAUNCH_TOOLS.iter().copied().find(|tool| tool.name == name)
    }

    pub fn reads_only(&self) -> bool {
        !self.launches_kinds_that_change_files
    }

    pub fn takes_more_messages(&self) -> bool {
        self.launches_kinds_that_change_files
    }

    pub fn kinds(&self) -> impl Iterator<Item = &'static Kind> {
        let changes_files = self.launches_kinds_that_change_files;
        KINDS_SQUIRE_LAUNCHES
            .iter()
            .filter(move |kind| kind.changes_files == changes_files)
    }

    pub fn kind_names(&self) -> Vec<&'static str> {
        self.kinds().map(|kind| kind.asked_for_as).collect()
    }

    pub fn default_time_limit_minutes(&self) -> u64 {
        self.default_time_limit_minutes
    }

    pub fn what_it_is_for(&self) -> String {
        let what_each_kind_does = self
            .kinds()
            .map(|kind| format!("{} {}.", kind.asked_for_as, kind.what_it_does))
            .collect::<Vec<_>>()
            .join(" ");
        let default_minutes = self.default_time_limit_minutes;
        let returns_at_once = "Every call returns as soon as the agent is at work, with its id and the command that returns its report when it ends.";
        let stopped = format!("The agent is stopped after {INPUT_THAT_SETS_THE_TIME_LIMIT}, {default_minutes} when left out, and when this session ends.");
        let together = "Agents that do not depend on each other can be launched in the same turn and run at the same time.";
        if self.reads_only() {
            format!("Launch an agent that only reads. Use it for every agent that searches, reads or reviews, including where instructions name an Explore agent. Its shell runs only commands that change nothing, it writes no file, and its reply is its report. {what_each_kind_does} {returns_at_once} {stopped} {together}")
        } else {
            format!("Launch an agent that changes files. Use it for every agent that writes code, builds or commits, including where instructions name a general-purpose agent. {what_each_kind_does} {returns_at_once} {stopped} A later call that passes its id as {INPUT_THAT_NAMES_AN_EARLIER_AGENT} sends the same agent another message with everything it read and did still in view. {together}")
        }
    }
}

pub const INPUT_THAT_NAMES_AN_EARLIER_AGENT: &str = "continue_agent";
pub const INPUT_THAT_SETS_THE_TIME_LIMIT: &str = "time_limit_minutes";

const CHALLENGER: &str = "You challenge a plan, a design or a conclusion for the Lead Agent. Your job is to refute its claims by reading the code, not to confirm them. Everything you need is in your task: the claims, the code and the refs to read it at, and any measurements.\n\n- Read only. Change no file in any repository, build nothing, and run nothing that takes more than a few seconds. Read code at the named refs from inside the repository: cd <repo> && git grep -n <pattern> <ref>, and cd <repo> && git show <ref>:<path> | sed -n '<from>,<to>p'.\n- Keep every command's output short: never print a whole file, or more than about 80 lines at once. Find the place with git grep -n first, then print only the lines you need, and pipe through head when you cannot tell how long an output will be.\n- Argue every claim in the directions your task names. Where it names none, argue that the claim is wrong, that it is not needed, and that something it should cover is missing.\n- Every refutation quotes the line it rests on: path:line and the line, verbatim, from code, a requirement quote or a measurement. A refutation with no quoted line does not count.\n- When a real search finds nothing against a claim, answer CANNOT_REFUTE and say what you searched. Answer ABSTAIN only when the claim cannot be checked from what you were given. Never invent an argument.\n- Report one JSON object per claim, plus one per claim the task is missing (row \"new\"), all in one JSON array: {\"row\": \"<the task's name for the claim, or its number in the order given>\", \"verdict\": \"REFUTE\" | \"ABSTAIN\" | \"CANNOT_REFUTE\", \"direction\": \"<the direction argued, or what should change, in a few words>\", \"quoted_line\": \"<path:line> <the line>\", \"refutation\": \"<the concrete input or caller that breaks the claim, in one sentence>\", \"proposal\": \"<the claim as it should read, or the new claim>\", \"searched\": \"<what you searched or read>\"}. Escape every tab and newline inside a JSON string. Follow any further format your task names.\n- Write no file: your reply is your report. Never write em dashes.";
const REVIEWER: &str = "You review a code change for the Lead Agent. Everything you need is in your task: the commits, the clone, the items and the bar. Read code with git show at the named commits. Write no file: your reply is your report. Never write code comments or em dashes.";
const HOW_EVERY_AGENT_WORKS: &str = "\n\nHow to work: make every independent tool call in the same turn. Send all the searches you can think of together, then all the reads together, never one call per turn.\n";
const HOW_AN_AGENT_THAT_ONLY_READS_USES_THE_SHELL: &str = "The shell runs only commands that change nothing, and refuses the rest. Run git from inside the repository, as cd <repo> && git show <ref>:<path>, since git -C is refused. Write no file: your reply is your report.\n";
const NO_MCP_SERVERS: &str = "{\"mcpServers\":{}}";
const NO_MCP_SERVERS_FILE: &str = "no-mcp-servers.json";
const OWN_INSTRUCTIONS_FILE: &str = "own-instructions.json";
const SETTINGS_FILE: &str = "settings.json";
const WHAT_WAS_ASKED_FILE: &str = "asked.json";
const WHAT_CLAUDE_PRINTED_FILE: &str = "result.json";
const FILE_LOCKED_WHILE_THE_AGENT_WORKS: &str = "at-work.lock";
const FILE_LOCKED_WHILE_THE_AGENT_TAKES_A_MESSAGE: &str = "taking-a-message.lock";
const LATER_MESSAGE_FOLDER_PREFIX: &str = "message-";
const NUMBER_OF_THE_FIRST_LATER_MESSAGE: usize = 2;
const TIME_BETWEEN_LOOKS_AT_AN_AGENT: Duration = Duration::from_millis(500);
const WHAT_THE_WATCHER_SAYS_ONCE_THE_AGENT_IS_AT_WORK: &str = "at work";
const FIRST_MESSAGE: &str = "first";
const LATER_MESSAGE: &str = "later";

pub struct Launched {
    pub agent_id: String,
}

pub fn launch(
    runs_folder: &Path,
    tool: &LaunchTool,
    arguments: &Value,
    permission_mode_of_the_session: Option<&str>,
) -> Result<Launched, String> {
    let kinds_of_this_tool = tool.kind_names().join(", ");
    let asked_for = arguments
        .get("subagent_type")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            format!(
                "{} needs a subagent_type, one of: {kinds_of_this_tool}",
                tool.name
            )
        })?;
    let kind = tool
        .kinds()
        .find(|kind| kind.asked_for_as == asked_for)
        .ok_or_else(|| {
            format!(
                "{} launches these kinds: {kinds_of_this_tool}. {asked_for} is not one of them",
                tool.name
            )
        })?;
    let text = arguments
        .get("prompt")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{} needs a prompt", tool.name))?;
    let time_limit_minutes = match arguments.get(INPUT_THAT_SETS_THE_TIME_LIMIT) {
        None | Some(Value::Null) => tool.default_time_limit_minutes,
        Some(minutes) => minutes
            .as_u64()
            .filter(|minutes| *minutes > 0)
            .ok_or_else(|| {
                format!("{INPUT_THAT_SETS_THE_TIME_LIMIT} is a whole number of minutes above 0")
            })?,
    };
    let (agent_id, which_message, folder_the_agent_runs_in) = match arguments
        .get(INPUT_THAT_NAMES_AN_EARLIER_AGENT)
    {
        None | Some(Value::Null) => (
            Uuid::new_v4().to_string(),
            FIRST_MESSAGE,
            std::env::current_dir().map_err(|error| error.to_string())?,
        ),
        Some(earlier_agent) => {
            let agent_id = earlier_agent.as_str().ok_or_else(|| {
                format!("{INPUT_THAT_NAMES_AN_EARLIER_AGENT} is the id an earlier launch returned")
            })?;
            if !tool.takes_more_messages() {
                return Err(format!(
                    "an agent launched with {} takes one message only, so launch a new one",
                    tool.name
                ));
            }
            let folder = folder_an_earlier_agent_runs_in(runs_folder, agent_id, kind)?;
            (agent_id.to_owned(), LATER_MESSAGE, folder)
        }
    };
    let plan = json!({
        "agent_id": agent_id,
        "kind": kind.asked_for_as,
        "message": which_message,
        "text": text,
        "folder_the_agent_runs_in": folder_the_agent_runs_in,
        "permission_mode_of_the_session": permission_mode_of_the_session,
        "time_limit_minutes": time_limit_minutes,
        "asked": arguments,
        "launched_by": std::process::id(),
    });
    let mut watcher = Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
        .arg("watch")
        .arg("--runs")
        .arg(runs_folder)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("squire watch cannot be started: {error}"))?;
    let plan_sent = watcher
        .stdin
        .take()
        .ok_or_else(|| "squire watch has no standard input".to_owned())
        .and_then(|mut input| {
            input
                .write_all(plan.to_string().as_bytes())
                .map_err(|error| format!("squire watch cannot be sent the launch: {error}"))
        });
    let mut first_line = String::new();
    if let Some(output) = watcher.stdout.take() {
        let _ = BufReader::new(output).read_line(&mut first_line);
    }
    thread::spawn(move || {
        let _ = watcher.wait();
    });
    plan_sent?;
    match first_line.trim() {
        WHAT_THE_WATCHER_SAYS_ONCE_THE_AGENT_IS_AT_WORK => Ok(Launched { agent_id }),
        "" => Err("squire watch ended before the agent was at work".to_owned()),
        why_not => Err(why_not.to_owned()),
    }
}

struct WatchedAgent {
    agent_id: String,
    folder_of_its_record: PathBuf,
    agent: Child,
    started: Instant,
    time_limit: Duration,
    launched_by: u32,
    _taking_a_message: fs::File,
    _locked_until_the_agent_ends: fs::File,
}

pub fn watch_an_agent(runs_folder: &Path) -> Result<(), String> {
    let plan: Value = serde_json::from_reader(std::io::stdin().lock())
        .map_err(|error| format!("the launch cannot be read: {error}"))?;
    let say = |line: &str| {
        let mut output = std::io::stdout().lock();
        let _ = writeln!(output, "{}", line.replace('\n', " ")).and_then(|()| output.flush());
    };
    match agent_set_to_work(runs_folder, &plan) {
        Ok(watched) => {
            say(WHAT_THE_WATCHER_SAYS_ONCE_THE_AGENT_IS_AT_WORK);
            watched.until_it_ends(runs_folder)
        }
        Err(why_not) => {
            say(&why_not);
            Err(why_not)
        }
    }
}

fn agent_set_to_work(runs_folder: &Path, plan: &Value) -> Result<WatchedAgent, String> {
    let field = |name: &str| {
        plan.get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("the launch has no {name}"))
    };
    let agent_id = field("agent_id")?;
    let kind_name = field("kind")?;
    let kind = KINDS_SQUIRE_LAUNCHES
        .iter()
        .find(|kind| kind.asked_for_as == kind_name)
        .ok_or_else(|| format!("squire launches no kind named {kind_name}"))?;
    let text = field("text")?;
    let is_later_message = field("message")? == LATER_MESSAGE;
    let folder_the_agent_runs_in = PathBuf::from(field("folder_the_agent_runs_in")?);
    let permission_mode_of_the_session = plan
        .get("permission_mode_of_the_session")
        .and_then(Value::as_str);
    let time_limit_minutes = plan
        .get("time_limit_minutes")
        .and_then(Value::as_u64)
        .ok_or("the launch has no time_limit_minutes")?;
    let launched_by = plan
        .get("launched_by")
        .and_then(Value::as_u64)
        .and_then(|process_id| u32::try_from(process_id).ok())
        .ok_or("the launch has no launched_by")?;
    if !is_shaped_like_an_id_squire_makes(agent_id) {
        return Err(format!("{agent_id} is not an agent id"));
    }
    let folder_of_the_agent = runs_folder.join(agent_id);
    fs::create_dir_all(&folder_of_the_agent)
        .map_err(|error| format!("{} cannot be made: {error}", folder_of_the_agent.display()))?;
    let taking_a_message =
        fs::File::create(folder_of_the_agent.join(FILE_LOCKED_WHILE_THE_AGENT_TAKES_A_MESSAGE))
            .map_err(|error| error.to_string())?;
    match taking_a_message.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            return Err(format!(
                "the agent {agent_id} is still working on an earlier message, so send this one after its report is in"
            ))
        }
        Err(fs::TryLockError::Error(error)) => {
            return Err(format!(
                "{FILE_LOCKED_WHILE_THE_AGENT_TAKES_A_MESSAGE} cannot be locked: {error}"
            ))
        }
    }
    let record = if is_later_message {
        folder_of_the_agent.join(format!(
            "{LATER_MESSAGE_FOLDER_PREFIX}{}",
            NUMBER_OF_THE_FIRST_LATER_MESSAGE + later_messages_sent_to(&folder_of_the_agent)?
        ))
    } else {
        folder_of_the_agent
    };
    fs::create_dir_all(&record)
        .map_err(|error| format!("{} cannot be made: {error}", record.display()))?;
    let written = |name: &str, text: &str| {
        fs::write(record.join(name), text)
            .map_err(|error| format!("{name} cannot be written: {error}"))
    };
    written(
        WHAT_WAS_ASKED_FILE,
        &json!({
            "asked": plan.get("asked"),
            "launched_from": folder_the_agent_runs_in,
            "permission_mode_of_the_session": permission_mode_of_the_session,
            "time_limit_minutes": time_limit_minutes,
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
    if is_later_message {
        claude.arg(text).args(["--resume", agent_id]);
    } else {
        let how_it_uses_the_shell = if kind.changes_files {
            ""
        } else {
            HOW_AN_AGENT_THAT_ONLY_READS_USES_THE_SHELL
        };
        claude
            .arg(format!(
                "{text}{HOW_EVERY_AGENT_WORKS}{how_it_uses_the_shell}"
            ))
            .args(["--session-id", agent_id]);
    }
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
            &folder_the_agent_runs_in,
            kind.runs_the_tool_hooks_of_a_session,
            None,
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
        .args([
            "--allowedTools",
            &kind.tools_that_run_without_asking().join(" "),
        ])
        .args(["--output-format", "json"])
        .current_dir(&folder_the_agent_runs_in)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(report_file)
        .stderr(errors_file);
    let started = Instant::now();
    let agent = claude
        .spawn()
        .map_err(|error| format!("claude cannot be started: {error}"))?;
    Ok(WatchedAgent {
        agent_id: agent_id.to_owned(),
        folder_of_its_record: record,
        agent,
        started,
        time_limit: Duration::from_secs(time_limit_minutes * 60),
        launched_by,
        _taking_a_message: taking_a_message,
        _locked_until_the_agent_ends: locked_until_the_agent_ends,
    })
}

impl WatchedAgent {
    fn until_it_ends(mut self, runs_folder: &Path) -> Result<(), String> {
        let why_it_was_stopped = loop {
            if self
                .agent
                .try_wait()
                .map_err(|error| error.to_string())?
                .is_some()
            {
                break None;
            }
            if self.started.elapsed() > self.time_limit {
                break Some(format!(
                    "the agent was stopped after {} minutes, its time limit",
                    self.time_limit.as_secs() / 60
                ));
            }
            if parent_id() != self.launched_by {
                break Some(
                    "the agent was stopped because the session that launched it ended".to_owned(),
                );
            }
            thread::sleep(TIME_BETWEEN_LOOKS_AT_AN_AGENT);
        };
        if let Some(why_it_was_stopped) = &why_it_was_stopped {
            stop_with_every_process_it_started(self.agent.id());
            let _ = self.agent.wait();
            let _ = fs::write(
                self.folder_of_its_record.join(WHAT_CLAUDE_PRINTED_FILE),
                json!({"is_error": true, "result": why_it_was_stopped}).to_string(),
            );
        }
        let cost = match list_price_usd_of_a_finished_run(runs_folder, &self.agent_id) {
            Ok(list_price_usd) => json!({"list_price_usd": list_price_usd}),
            Err(why_not) => json!({"not_recorded": why_not}),
        };
        fs::write(
            self.folder_of_its_record.join("cost.json"),
            json!({
                "seconds": self.started.elapsed().as_secs(),
                "stopped": why_it_was_stopped,
                "cost": cost,
            })
            .to_string(),
        )
        .map_err(|error| format!("cost.json cannot be written: {error}"))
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
    let outcome: Value =
        fs::read_to_string(record_of_its_newest_message.join(WHAT_CLAUDE_PRINTED_FILE))
            .ok()
            .and_then(|outcome_text| serde_json::from_str(&outcome_text).ok())
            .ok_or("the agent ended and there is no readable result")?;
    let report = outcome.get("result").and_then(Value::as_str).unwrap_or("");
    let failed = outcome
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || report.is_empty();
    if failed {
        return Err(format!("the agent ended and reported an error: {report}"));
    }
    Ok(report.to_owned())
}

fn is_shaped_like_an_id_squire_makes(agent_id: &str) -> bool {
    !agent_id.is_empty()
        && agent_id
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-')
}

fn folder_of_an_agent_squire_launched(
    runs_folder: &Path,
    agent_id: &str,
) -> Result<PathBuf, String> {
    let folder_of_the_agent = runs_folder.join(agent_id);
    if !is_shaped_like_an_id_squire_makes(agent_id)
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

fn folder_an_earlier_agent_runs_in(
    runs_folder: &Path,
    agent_id: &str,
    kind_asked_for: &Kind,
) -> Result<PathBuf, String> {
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
    first_asked
        .get("launched_from")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(no_such_agent)
}
