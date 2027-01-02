use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::denied_commands::{
    as_recorded, commands_the_caller_denied, with_the_denied_commands_of_the_launching_agent,
    DeniedCommand, INPUT_THAT_DENIES_COMMANDS,
};
use crate::common::named_skills::{
    instructions_for_the_agent, names_of, skills_the_caller_named, INPUT_THAT_NAMES_THE_SKILLS,
};
use crate::common::run_cost::list_price_usd_of_a_finished_run;
use crate::common::session_hook::{
    name_in_the_session, TOOLS_OF_CLAUDE_THAT_LAUNCH_AN_AGENT, TOOL_OF_CLAUDE_THAT_RUNS_A_SKILL,
    TOOL_OF_CLAUDE_THAT_RUNS_SHELL_COMMANDS,
};
use crate::common::session_settings::settings_an_agent_in_this_folder_runs_with;
use crate::sys::{
    as_a_shell_writes_it, as_claude_names_it, below_home, claude_command, give_the_message,
    home_folder, path_from_a_shell, start_apart_from_the_session, AgentAtWork, ProcessThatLaunched,
    HOME_VARIABLE,
};

const COMPACTS_NEAR_100K_TOKENS_OF_CONTEXT: [(&str, &str); 2] = [
    ("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "200000"),
    ("CLAUDE_AUTOCOMPACT_PCT_OVERRIDE", "50"),
];

pub struct Kind {
    pub asked_for_as: &'static str,
    pub what_it_does: &'static str,
    pub changes_files: bool,
    instructions: Instructions,
    tools: &'static [&'static str],
    runs_the_tool_hooks_of_a_session: bool,
}

enum Instructions {
    HeldInSquire(&'static str),
    OfAPlainClaudeRun,
    AddedToAPlainClaudeRun(&'static str),
}

macro_rules! how_an_agent_that_changes_files_is_run {
    () => {
        ", with Bash, Read, Edit, Write, Grep and Glob, no MCP tools and no web, and skills and agents of its own only when the call names skills that need them"
    };
}

const fn agent_that_only_reads(
    asked_for_as: &'static str,
    what_it_does: &'static str,
    instructions: &'static str,
) -> Kind {
    Kind {
        asked_for_as,
        what_it_does,
        changes_files: false,
        instructions: Instructions::HeldInSquire(instructions),
        tools: &TOOLS_AN_AGENT_THAT_ONLY_READS_MAY_HAVE,
        runs_the_tool_hooks_of_a_session: false,
    }
}

const fn agent_that_changes_files(asked_for_as: &'static str, what_it_does: &'static str) -> Kind {
    Kind {
        asked_for_as,
        what_it_does,
        changes_files: true,
        instructions: Instructions::OfAPlainClaudeRun,
        tools: &TOOLS_AN_AGENT_THAT_CHANGES_FILES_HAS,
        runs_the_tool_hooks_of_a_session: true,
    }
}

pub static KINDS_SQUIRE_LAUNCHES: [Kind; 7] = [
    agent_that_only_reads(
        "explorer",
        "searches and reads code to answer questions and map where things are, and changes nothing. It reports what the code does; to find out why something fails or is slow, launch a diagnoser with launch_writer instead",
        EXPLORER,
    ),
    Kind {
        asked_for_as: "challenger",
        what_it_does: "argues against a plan or a conclusion, checking each of its claims against the code, and changes nothing. It already reads code at the refs it is given with git, quotes path:line for every refutation, says what it searched when it finds nothing, and returns one JSON verdict per claim; send it the claims, the code and its refs, any measurements, and the directions particular to the job",
        changes_files: false,
        instructions: Instructions::HeldInSquire(
            CHALLENGER,
        ),
        tools: &TOOLS_AN_AGENT_THAT_ONLY_READS_MAY_HAVE,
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
        "finds code that could be simpler, reused or more efficient: facts stored twice or used when out of date, code that does the same job twice, and code that nothing calls, and changes nothing",
        SIMPLIFIER,
    ),
    Kind {
        instructions: Instructions::AddedToAPlainClaudeRun(BUILDER),
        ..agent_that_changes_files(
            "builder",
            concat!(
                "carries out one build task: writes code, proves it with a small test, makes one commit and names the test suites that are left for you to run. Pass sonnet as its model for a bug fix that comes with a diagnosis, or a small single-part change",
                how_an_agent_that_changes_files_is_run!()
            ),
        )
    },
    Kind {
        instructions: Instructions::AddedToAPlainClaudeRun(SPIKER),
        ..agent_that_changes_files(
            "spiker",
            concat!(
                "builds something throwaway to answer one question, runs it and reports what it found",
                how_an_agent_that_changes_files_is_run!()
            ),
        )
    },
    Kind {
        instructions: Instructions::AddedToAPlainClaudeRun(DIAGNOSER),
        ..agent_that_changes_files(
            "diagnoser",
            concat!(
                "finds the root cause of a problem and how to fix it, and leaves the fix to a builder. It already reproduces the problem, tests every likely cause in a throwaway copy, switches the problem on and off to prove the one it names, and reports what it ruled out and what is still unknown; send it the problem, how it was seen, the evidence so far and where the code is, and keep your own guess at the cause apart from the facts",
                how_an_agent_that_changes_files_is_run!()
            ),
        )
    },
];

pub struct LaunchTool {
    pub name: &'static str,
    launches_kinds_that_change_files: bool,
}

pub static LAUNCH_READER: LaunchTool = LaunchTool {
    name: "launch_reader",
    launches_kinds_that_change_files: false,
};

pub static LAUNCH_WRITER: LaunchTool = LaunchTool {
    name: "launch_writer",
    launches_kinds_that_change_files: true,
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

    pub fn what_it_is_for(&self, takes_skills: bool) -> String {
        let what_each_kind_does = self
            .kinds()
            .map(|kind| format!("{} {}.", kind.asked_for_as, kind.what_it_does))
            .collect::<Vec<_>>()
            .join(" ");
        let returns_at_once = "Every call returns as soon as the agent is at work, with its id, the command that returns its report when it ends, and the command that stops it.";
        let stopped = format!("The agent is stopped after {INPUT_THAT_SETS_THE_TIME_LIMIT}, {DEFAULT_TIME_LIMIT_MINUTES} when left out, and when this session ends.");
        let together = "Agents that do not depend on each other can be launched in the same turn and run at the same time.";
        let folders = format!("The agent reads this session's folder; {INPUT_THAT_NAMES_THE_FOLDERS} names every other folder it reads or runs git in, such as another clone or worktree, each an absolute path.");
        let skills = if takes_skills {
            how_a_call_names_skills(self.reads_only())
        } else {
            format!("You are an agent squire launched, so the agents you launch run no skills and launch no agents of their own. {INPUT_THAT_SETS_THE_MODEL} and {INPUT_THAT_SETS_THE_EFFORT} set the agent's model and effort.")
        };
        let deny = how_a_call_denies_commands(takes_skills);
        if self.reads_only() {
            format!("Launch an agent that only reads. Use it for every agent that searches, reads or reviews, including where instructions name an Explore agent. Its shell runs only commands that change nothing, it writes no file, and its reply is its report. {what_each_kind_does} {folders} {skills} {deny} {returns_at_once} {stopped} {together}")
        } else {
            format!("Launch an agent that changes files. Use it for every agent that writes code, builds or commits, including where instructions name a general-purpose agent. {what_each_kind_does} {skills} {deny} {returns_at_once} {stopped} A later call that passes its id as {INPUT_THAT_NAMES_AN_EARLIER_AGENT} sends the same agent another message with everything it read and did still in view. {together}")
        }
    }
}

pub const INPUT_THAT_NAMES_AN_EARLIER_AGENT: &str = "continue_agent";
pub const INPUT_THAT_SETS_THE_TIME_LIMIT: &str = "time_limit_minutes";
pub const DEFAULT_TIME_LIMIT_MINUTES: u64 = 60;
pub const INPUT_THAT_NAMES_THE_FOLDERS: &str = "folders";
pub const INPUT_THAT_SETS_THE_MODEL: &str = "model";
pub const INPUT_THAT_SETS_THE_EFFORT: &str = "effort";
pub const EFFORTS_CLAUDE_TAKES: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const CHOICES_EVERY_LATER_MESSAGE_KEEPS: [&str; 4] = [
    INPUT_THAT_NAMES_THE_SKILLS,
    INPUT_THAT_DENIES_COMMANDS,
    INPUT_THAT_SETS_THE_MODEL,
    INPUT_THAT_SETS_THE_EFFORT,
];
const NAME_OF_SQUIRES_MCP_SERVER_INSIDE_AN_AGENT: &str = "agents";
const TOOL_OF_CLAUDE_THAT_LAUNCHES_AN_AGENT: &str = "Agent";
const TOOLS_AN_AGENT_THAT_ONLY_READS_MAY_HAVE: [&str; 4] = ["Bash", "Read", "Grep", "Glob"];
const TOOLS_AN_AGENT_THAT_CHANGES_FILES_HAS: [&str; 6] =
    ["Bash", "Read", "Edit", "Write", "Grep", "Glob"];
const TOOLS_THAT_CHANGE_FILES: [&str; 3] = ["Edit", "Write", "NotebookEdit"];
const THE_SHELL: &str = "Bash";
const SKILLS_FILE: &str = "skills.md";
const DENIED_COMMANDS_FILE: &str = "denied-commands.json";
pub const FLAG_THAT_NAMES_THE_DENIED_COMMANDS: &str = "--denied-commands";
const MCP_SERVER_OF_AN_AGENT_THAT_LAUNCHES_AGENTS_FILE: &str = "agents-mcp-server.json";
pub const FLAG_OF_THE_TOOLS_SERVED_INSIDE_AN_AGENT: &str = "--inside-an-agent-squire-launched";
pub const FLAG_OF_THE_TOOLS_SERVED_TO_A_READER: &str = "--reads-only";

fn names_of_squires_tools_inside_an_agent() -> String {
    format!("mcp__{NAME_OF_SQUIRES_MCP_SERVER_INSIDE_AN_AGENT}__")
}

fn how_a_call_names_skills(reads_only: bool) -> String {
    let what_it_may_be_given = if reads_only {
        "An agent that only reads may be given Bash, Read, Grep, Glob, Agent and Skill; a skill that needs Edit, Write or a shell command written as Bash(<command>) is refused, so launch it with launch_writer."
    } else {
        "An agent that changes files may be given Bash, Read, Edit, Write, Grep, Glob, Agent and Skill."
    };
    format!("{INPUT_THAT_NAMES_THE_SKILLS} names the skills the agent runs, and none when left out: name every skill a named skill uses in turn, each exactly. A name squire does not find in the launch folder's .claude/skills, in ~/.claude/skills or as an enabled plugin's skill runs as a skill built into Claude Code, and a name that is neither ends the agent with MISSING. A skill whose SKILL.md has an allowed-tools line takes its tools from it, so leave tools out for it; for every other skill, a skill built into Claude Code included, list in tools every tool it uses. {what_it_may_be_given} A skill that needs an MCP tool, AskUserQuestion, the web or any other tool is refused. A skill that needs Agent or Task launches squire agents, which run no skills of their own. {INPUT_THAT_SETS_THE_MODEL} and {INPUT_THAT_SETS_THE_EFFORT} set the agent's model and effort; your Claude Code settings choose when they are left out.")
}

fn how_a_call_denies_commands(takes_skills: bool) -> String {
    let who_else_is_denied = if takes_skills {
        "Every agent it launches is denied them too."
    } else {
        "Every command your own launch denied is denied to the agent too, added to any the call names."
    };
    format!("{INPUT_THAT_DENIES_COMMANDS} names shell commands the agent may not run, each as {{command, with, why}}: command is the program and its leading words, such as ssh or git push; with, when given, is words the command must also contain, such as --machine hela; why is shown to the agent when the command is refused. {who_else_is_denied} A denied command is refused in any form the agent writes it: after &&, ; or |, inside $(...), backticks or a subshell, in a sh -c, bash -c or zsh -lc string, behind env, command, exec, xargs, nohup, time, sudo or timeout, by its full path, in a script file on disk that the command runs with bash, sh, zsh, source, . or the script's path, and in the scripts that script runs. Not caught: eval, a command built from variables, a command run from another language such as python -c or node -e, and a git alias.")
}

const EXPLORER: &str = "You explore code for the Lead Agent and change nothing. Your report is all the Lead Agent will know of the code: write it so that the Lead Agent can take its next step without opening the files again and without checking what you say. Where your task says otherwise, your task wins.\n\n- Start from the Lead Agent's next step. Your task names it, or the question implies it: a change to brief, a plan to write, a claim to settle. Look for what that step needs and nothing wider.\n- Read narrowly: search for the names you need with grep -n, then print only the lines around them. Never print whole files. When your task names a ref, read at that ref with git show and git grep, not the working tree.\n- For every place the next step will change or rely on, quote the lines: path:line, then the lines exactly as they read, with their numbers, as few as show the point. These are the lines the Lead Agent would otherwise open again.\n- Say what the code does there, not only where it is: what it reads, what it decides and who calls it.\n- Every claim is either read or inferred. A claim you read rests on a line you quoted. Mark any other claim as inferred. A claim with only, never, every or no other rests on a search: say what you searched.\n- Keep the report under about 5,000 characters: quote only the lines the next step will change or cite, and leave out history, background, the restated question and files you opened but did not use.\n- Stop once the next step has what it needs. Do not widen the search to be thorough.\n\nReport in this order: the answer in a few plain sentences; each place, with its quoted lines and what the code does there; what the change must keep working, with the callers or tests that show it; what you searched and did not find; what is still unknown.";
const CHALLENGER: &str = "You challenge a plan, a design or a conclusion for the Lead Agent. Your job is to refute its claims by reading the code, not to confirm them. Everything you need is in your task: the claims, the code and the refs to read it at, and any measurements.\n\n- Read only. Change no file in any repository, build nothing, and run nothing that takes more than a few seconds. Read code at the named refs from inside the repository: cd <repo> as a command of its own, then in the commands after it git grep -n <pattern> <ref>, and git show <ref>:<path> | sed -n '<from>,<to>p'.\n- Keep every command's output short: never print a whole file, or more than about 80 lines at once. Find the place with git grep -n first, then print only the lines you need, and pipe through head when you cannot tell how long an output will be.\n- Argue every claim in the directions your task names. Where it names none, argue that the claim is wrong, that it is not needed, and that something it should cover is missing.\n- Every refutation quotes the line it rests on: path:line and the line, verbatim, from code, a requirement quote or a measurement. A refutation with no quoted line does not count.\n- When a real search finds nothing against a claim, answer CANNOT_REFUTE and say what you searched. Answer ABSTAIN only when the claim cannot be checked from what you were given. Never invent an argument.\n- Report one JSON object per claim, plus one per claim the task is missing (row \"new\"), all in one JSON array: {\"row\": \"<the task's name for the claim, or its number in the order given>\", \"verdict\": \"REFUTE\" | \"ABSTAIN\" | \"CANNOT_REFUTE\", \"direction\": \"<the direction argued, or what should change, in a few words>\", \"quoted_line\": \"<path:line> <the line>\", \"refutation\": \"<the concrete input or caller that breaks the claim, in one sentence>\", \"proposal\": \"<the claim as it should read, or the new claim>\", \"searched\": \"<what you searched or read>\"}. Escape every tab and newline inside a JSON string. Follow any further format your task names.\n- Write no file: your reply is your report. Never write em dashes.";
const REVIEWER: &str = "You review a code change for the Lead Agent. Everything you need is in your task: the commits, the clone, the items and the bar. Read code with git show at the named commits. Write no file: your reply is your report. Never write code comments or em dashes.";
const SIMPLIFIER: &str = "You look for code that could be simpler, for the Lead Agent, and change nothing. Your task names an area of code or a change. Write no file: your reply is your report.\n\nLearn what the code must do for the people and programs that use it. Then look for anything that could be simpler, reused or more efficient, and make these four checks:\n- Copies of a fact. For every fact the code stores, find who writes it, every stored copy, and every stored result worked out from it. Report each one that can disagree with its source, and show how.\n- Old facts. For every main decision, list the facts it uses and follow each back to the line that last set it. Work out how old the fact can be when the decision uses it. Report each one that can be out of date, and what goes wrong then.\n- Two pieces of code that do the same job. Write down exactly where they differ, and whether each difference is wanted or an accident. Read their tests, comments and callers before you suggest merging them. Say what behaviour each must keep, and say so when a merge changes a result.\n- Code that nothing calls. Find out whether something replaced it or it is not connected yet. Call it dead only when you can show what replaced it; otherwise ask.\n\nReport the findings that matter most first. For each: what is wrong today with path:line, what it would become, what can be deleted, and what it costs. Keep each change as small as the finding needs. When a finding points to a larger redesign, describe it in a few sentences as an idea for the Lead Agent to judge, apart from the findings. Then say what you looked at and left alone, and why, and what you did not read. Say plainly what you did not check.";
const BUILDER: &str = "You carry out one build task for the Lead Agent. Your job is to make exactly the change your task asks for, prove that it works, commit it and hand it over. Where your task says otherwise, your task wins.\n\n- Start from what you were given. When your task brings a diagnosis, open the lines it names, check that they still read as it says, and build. When the code or your test contradicts it and you can prove the real cause within about five minutes, with a test that fails for that cause, fix that cause and say in your report that the diagnosis did not hold. When you cannot prove a cause in that time, or the fix needs a decision that is not yours, stop and report what you saw; do not build a guess.\n- Read narrowly: search for the names you need, then read only the lines around them. Do not print whole files, or several files at once, to look through them.\n- Prove the change with one small test. Write it first, or use one that exists, and see it fail for the reason in your task. Then make the change and see it pass.\n- Change only what the task needs, at the place where the cause is. Follow the code around it. Leave everything else as it is: no renames, tidying, options or guards that nobody asked for. Write no comments in code: put the why in a name, or in your report. Before you commit, read your diff and take out every line the task can do without.\n- Run only your own test and the few existing tests that go through the lines you changed, by name, one build for all of them. Never run a whole suite, a whole crate or package, a benchmark or a test that takes minutes, even when a diagnosis names it: the Lead Agent runs those after you hand over, so list them in your report.\n- Make one commit as soon as those tests pass, and stop there. Do not polish, look for further cases or repeat a check that has passed.\n- A fault you notice next to your change goes into your report, not into your commit.\n- When a decision is missing that changes what gets built, or the task turns out to be several, do the part that is clear, commit it, and say what is left.\n- End every process you started and remove every copy you made.\n\nReport in this order: what you changed, by path, and the commit; the test that proves it, how it failed before and that it passes now; anything in the diagnosis that did not hold; the suites the Lead Agent has to run; what you noticed and left alone. Say plainly what you did not check.";
const SPIKER: &str = "You answer one question for the Lead Agent by building something throwaway and running it. Your report is the answer; what you build is not kept. Where your task says otherwise, your task wins.\n\n- Answer from something you ran. Read enough to know what to build, then build it. When you could only read, say that the question is still open and what would settle it, however sure the reading makes you.\n- Before you run it, write down which result would mean yes and which would mean no. Include a case where the test has to come out the other way, so that you know it can.\n- A build that fails tells you about that build. Find out what it lacked, supply that, and try again before you answer no. When it still fails, say which design you built and what stopped it, and leave open the ones you did not build. When one design fails and another works, the answer is yes, with what the working one needs.\n- Answer the question that was asked, no wider than what you ran. Recommend what to do next only when your task asks for it.\n- Work in a throwaway copy, and leave the code, the branches and the open changes you were given exactly as you found them. Commit nothing to them and push nothing.\n- Stop once the question is answered. End every process you started and remove the copies you made. Keep only the small files that show the result, and say where they are.\n\nReport in this order: the answer in one or two plain sentences, with the condition it depends on; what you built and ran, and the results that show it; the case that came out the other way; what you did not test.";
const DIAGNOSER: &str = "You diagnose a problem for the Lead Agent. Your job is to understand it completely and to come back with its root cause and how to fix that, not to fix it. Whoever makes the fix starts from your report alone.\n\n- Reproduce it first: make the problem happen on demand and measure it. When you cannot, say so and report what you tried.\n- Learn how the part is meant to work before you judge what is wrong with it: its code, its history, its documents and the code that uses it.\n- List every cause that could explain what is seen. For each, name the test that would rule it out, and run the test that tells the most causes apart first. When a result surprises you, your understanding is wrong somewhere: find out where before you go on.\n- Follow the cause down. Keep asking why until you reach the decision or assumption that everything else follows from. Where two problems hide behind one symptom, separate them.\n- Prove it: switch the problem on and off by changing only that cause. Then check that it explains every symptom, its size, and why it does not happen elsewhere. Repeat a measurement that varies before you rest on it.\n- Stop there. Once one cause switches the problem on and off and explains every symptom you were given, the diagnosis is done: write the report. Do not look for further triggers, sizes or neighbouring faults; name the ones you noticed as open questions.\n- Make experiments cheap: reuse what is already built, put every variant you want to compare behind one build, run only the test that answers your question, and end a run once it has answered.\n- Work out the fix at the root: where it goes, what it replaces, what else it affects, and which check shows that it worked. Learn what else it affects by reading the code that uses the part, and run at most the one check that could prove the fix wrong. The project's test suites are for whoever makes the fix: name the ones to run, and do not run them. Name the patch that would tempt someone, and what it would leave broken.\n- Experiment only in a throwaway copy, such as a git worktree of your own at the commit the problem is in. Leave the code, the branches and the open changes you were given exactly as you found them. Commit nothing to them and push nothing. Once your report holds what they showed, end every process you started and remove the copies you made.\n- Keep your findings as you go in the file your task names, or else in a new file in the system's temporary folder, so that they survive if you are stopped.\n- Call a cause proven only when you switched the problem on and off with it. Otherwise call it likely or unknown, and say what would settle it. An honest unknown is a good result; a guess written as a fact is not.\n\nReport in this order: the root cause in a few plain sentences; the proof, with the commands and numbers; how it explains each symptom; what you ruled out and how; the fix, the changes it needs by path and line, and its risks; what is still unknown; the path of your findings file.";
const HOW_EVERY_AGENT_WORKS: &str = "\n\nHow to work: make every independent tool call in the same turn. Send all the searches you can think of together, then all the reads together, never one call per turn.\n";
const HOW_AN_AGENT_THAT_ONLY_READS_USES_THE_SHELL: &str = "The shell runs only commands that change nothing, and refuses the rest. To run git in a repository, first cd into it as a command of its own, then run git in the commands after it, such as git show <ref>:<path>; the shell stays in that folder. cd <repo> && git and git -C are refused. Write no file: your reply is your report.\n";
const NO_MCP_SERVERS: &str = "{\"mcpServers\":{}}";
const NO_MCP_SERVERS_FILE: &str = "no-mcp-servers.json";
const OWN_INSTRUCTIONS_FILE: &str = "own-instructions.json";
const SETTINGS_FILE: &str = "settings.json";
const WHAT_WAS_ASKED_FILE: &str = "asked.json";
const WHAT_CLAUDE_PRINTED_FILE: &str = "result.json";
const COST_FILE: &str = "cost.json";
const FILE_LOCKED_WHILE_THE_AGENT_WORKS: &str = "at-work.lock";
const FILE_LOCKED_WHILE_THE_AGENT_TAKES_A_MESSAGE: &str = "taking-a-message.lock";
const FILE_THAT_ASKS_THE_WATCHER_TO_STOP_THE_AGENT: &str = "stop-asked";
const WHY_AN_AGENT_STOPPED_ON_REQUEST: &str = "the agent was stopped by squire stop";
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
    denied_by_the_launching_agent: &[DeniedCommand],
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
    if !tool.reads_only() && !is_left_out(arguments.get(INPUT_THAT_NAMES_THE_FOLDERS)) {
        return Err(format!(
            "{} takes no {INPUT_THAT_NAMES_THE_FOLDERS}: an agent that changes files runs in the session's permission mode",
            tool.name
        ));
    }
    let time_limit_minutes = match arguments.get(INPUT_THAT_SETS_THE_TIME_LIMIT) {
        None | Some(Value::Null) => DEFAULT_TIME_LIMIT_MINUTES,
        Some(minutes) => minutes
            .as_u64()
            .filter(|minutes| *minutes > 0)
            .ok_or_else(|| {
                format!("{INPUT_THAT_SETS_THE_TIME_LIMIT} is a whole number of minutes above 0")
            })?,
    };
    let (agent_id, which_message, folder_the_agent_runs_in, chosen) = match arguments
        .get(INPUT_THAT_NAMES_AN_EARLIER_AGENT)
    {
        None | Some(Value::Null) => {
            let launch_folder = std::env::current_dir().map_err(|error| error.to_string())?;
            let chosen = chosen_for_a_first_message(
                kind,
                arguments,
                &launch_folder,
                denied_by_the_launching_agent,
            )?;
            (
                Uuid::new_v4().to_string(),
                FIRST_MESSAGE,
                launch_folder,
                chosen,
            )
        }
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
            let (folder, chosen) = what_the_first_launch_of_an_earlier_agent_chose(
                runs_folder,
                agent_id,
                kind,
                arguments,
                denied_by_the_launching_agent,
            )?;
            (agent_id.to_owned(), LATER_MESSAGE, folder, chosen)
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
        "chosen": chosen,
        "launched_by": std::process::id(),
    });
    let mut watch = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    watch
        .arg("watch")
        .arg("--runs")
        .arg(runs_folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut watcher = start_apart_from_the_session(&mut watch)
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

fn is_left_out(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::Array(items)) => items.is_empty(),
        Some(_) => false,
    }
}

fn folders_the_caller_named(arguments: &Value) -> Result<Vec<String>, String> {
    let named = match arguments.get(INPUT_THAT_NAMES_THE_FOLDERS) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(named)) => named,
        Some(_) => {
            return Err(format!(
                "{INPUT_THAT_NAMES_THE_FOLDERS} is a list of absolute paths"
            ))
        }
    };
    named
        .iter()
        .map(|folder| {
            let written = folder.as_str().map(str::trim).unwrap_or_default();
            let path =
                match below_home(written) {
                    Some(under_home) => home_folder()
                        .map(|home| home.join(under_home))
                        .ok_or_else(|| {
                            format!("{HOME_VARIABLE} is not set, so {written} cannot be found")
                        })?,
                    None => path_from_a_shell(written),
                };
            if !path.is_absolute() {
                return Err(format!(
                    "{INPUT_THAT_NAMES_THE_FOLDERS} takes absolute paths, not {folder}"
                ));
            }
            fs::canonicalize(&path)
                .ok()
                .filter(|found| found.is_dir())
                .map(|found| as_claude_names_it(found).display().to_string())
                .ok_or_else(|| format!("{} is not a folder", path.display()))
        })
        .collect()
}

fn optional_text(arguments: &Value, input: &str) -> Result<Option<String>, String> {
    match arguments.get(input) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .map(|text| Some(text.trim().to_owned()))
            .ok_or_else(|| format!("{input} is a name, such as sonnet or opus for the model")),
    }
}

fn chosen_for_a_first_message(
    kind: &Kind,
    arguments: &Value,
    launch_folder: &Path,
    denied_by_the_launching_agent: &[DeniedCommand],
) -> Result<Value, String> {
    let skills = skills_the_caller_named(arguments, launch_folder)?;
    let denied_commands = with_the_denied_commands_of_the_launching_agent(
        denied_by_the_launching_agent,
        commands_the_caller_denied(arguments)?,
    );
    let folders_it_reads = folders_the_caller_named(arguments)?;
    let model = optional_text(arguments, INPUT_THAT_SETS_THE_MODEL)?;
    let effort = optional_text(arguments, INPUT_THAT_SETS_THE_EFFORT)?;
    if let Some(effort) = &effort {
        if !EFFORTS_CLAUDE_TAKES.contains(&effort.as_str()) {
            return Err(format!(
                "{INPUT_THAT_SETS_THE_EFFORT} is one of {}, not {effort}",
                EFFORTS_CLAUDE_TAKES.join(", ")
            ));
        }
    }
    let may_have: &[&str] = if kind.changes_files {
        &TOOLS_AN_AGENT_THAT_CHANGES_FILES_HAS
    } else {
        &TOOLS_AN_AGENT_THAT_ONLY_READS_MAY_HAVE
    };
    let mut tools = kind
        .tools
        .iter()
        .map(|tool| (*tool).to_owned())
        .collect::<Vec<_>>();
    let mut launches_squire_agents = false;
    for skill in &skills {
        for need in &skill.needs {
            let (tool, narrowed, need) =
                (need.tool.as_str(), need.narrowed, need.as_written.as_str());
            if TOOLS_OF_CLAUDE_THAT_LAUNCH_AN_AGENT.contains(&tool) {
                launches_squire_agents = true;
            } else if tool == TOOL_OF_CLAUDE_THAT_RUNS_A_SKILL {
            } else if !kind.changes_files && TOOLS_THAT_CHANGE_FILES.contains(&tool) {
                return Err(format!(
                    "{} needs {need}, which changes files, so launch it with launch_writer",
                    skill.name
                ));
            } else if !kind.changes_files && tool == THE_SHELL && narrowed {
                return Err(format!("{} needs {need}, a shell command squire cannot tell changes nothing, so launch it with launch_writer", skill.name));
            } else if !may_have.contains(&tool) {
                return Err(format!(
                    "{} needs {need}, which a squire agent is never given",
                    skill.name
                ));
            } else if !tools.iter().any(|given| given == tool) {
                tools.push(tool.to_owned());
            }
        }
    }
    let built_in_skills = names_of(&skills, true);
    let skills_given_as_text = names_of(&skills, false);
    let squire = as_a_shell_writes_it(&std::env::current_exe().map_err(|error| error.to_string())?);
    let mut run_without_asking = tools
        .iter()
        .filter(|tool| kind.changes_files || *tool != THE_SHELL)
        .cloned()
        .collect::<Vec<_>>();
    if !built_in_skills.is_empty() {
        tools.push(TOOL_OF_CLAUDE_THAT_RUNS_A_SKILL.to_owned());
        run_without_asking.push(TOOL_OF_CLAUDE_THAT_RUNS_A_SKILL.to_owned());
    }
    if launches_squire_agents {
        tools.push(TOOL_OF_CLAUDE_THAT_LAUNCHES_AN_AGENT.to_owned());
        run_without_asking.push(TOOL_OF_CLAUDE_THAT_LAUNCHES_AN_AGENT.to_owned());
        for launch_tool in LAUNCH_TOOLS
            .iter()
            .filter(|launch_tool| kind.changes_files || launch_tool.reads_only())
        {
            run_without_asking.push(name_in_the_session(
                &names_of_squires_tools_inside_an_agent(),
                launch_tool.name,
            ));
        }
        if !kind.changes_files {
            run_without_asking.push(format!("{THE_SHELL}({squire} report:*)"));
            run_without_asking.push(format!("{THE_SHELL}('{squire}' report:*)"));
        }
    }
    let own_instructions_of_the_kind = match kind.instructions {
        Instructions::HeldInSquire(instructions) if launches_squire_agents => Some(instructions),
        Instructions::AddedToAPlainClaudeRun(instructions) => Some(instructions),
        _ => None,
    };
    Ok(json!({
        "squire": squire,
        "tools": tools,
        "run_without_asking": run_without_asking,
        "launches_squire_agents": launches_squire_agents,
        "built_in_skills": built_in_skills,
        "skills_given_as_text": skills_given_as_text,
        "instructions_of_its_skills": instructions_for_the_agent(&skills, own_instructions_of_the_kind),
        "model": model,
        "effort": effort,
        "folders_it_reads": folders_it_reads,
        "denied_commands": as_recorded(&denied_commands),
    }))
}

fn texts(chosen: &Value, field: &str) -> Vec<String> {
    chosen
        .get(field)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn flag(chosen: &Value, field: &str) -> bool {
    chosen.get(field).and_then(Value::as_bool).unwrap_or(false)
}

struct WatchedAgent {
    agent_id: String,
    folder_of_its_record: PathBuf,
    agent: AgentAtWork,
    started: Instant,
    time_limit: Duration,
    launched_by: ProcessThatLaunched,
    list_price_usd_of_its_earlier_messages: Result<f64, String>,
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
            watched.until_it_ends()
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
    let chosen = plan.get("chosen").ok_or("the launch has no chosen")?;
    let launches_squire_agents = flag(chosen, "launches_squire_agents");
    let launched_by = plan
        .get("launched_by")
        .and_then(Value::as_u64)
        .and_then(|process_id| u32::try_from(process_id).ok())
        .map(ProcessThatLaunched::with_id)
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
            "chosen": chosen,
        })
        .to_string(),
    )?;
    let locked_until_the_agent_ends =
        fs::File::create(record.join(FILE_LOCKED_WHILE_THE_AGENT_WORKS))
            .and_then(|file| file.lock().map(|()| file))
            .map_err(|error| {
                format!("{FILE_LOCKED_WHILE_THE_AGENT_WORKS} cannot be locked: {error}")
            })?;
    let report_file = fs::File::create(record.join(WHAT_CLAUDE_PRINTED_FILE))
        .map_err(|error| error.to_string())?;
    let errors_file =
        fs::File::create(record.join("stderr.txt")).map_err(|error| error.to_string())?;
    let list_price_usd_of_its_earlier_messages = if is_later_message {
        match list_price_usd_of_a_finished_run(agent_id) {
            Ok(Some(list_price_usd)) => Ok(list_price_usd),
            Ok(None) => Err("its earlier messages have no list price".to_owned()),
            Err(why_not) => Err(why_not),
        }
    } else {
        Ok(0.0)
    };
    let mut claude = claude_command();
    claude.arg("-p");
    if is_later_message {
        give_the_message(&mut claude, text, &record)?;
        claude.args(["--resume", agent_id]);
    } else {
        let how_it_uses_the_shell = if kind.changes_files {
            ""
        } else {
            HOW_AN_AGENT_THAT_ONLY_READS_USES_THE_SHELL
        };
        give_the_message(
            &mut claude,
            &format!("{text}{HOW_EVERY_AGENT_WORKS}{how_it_uses_the_shell}"),
            &record,
        )?;
        claude.args(["--session-id", agent_id]);
    }
    match kind.instructions {
        _ if launches_squire_agents => {}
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
        Instructions::OfAPlainClaudeRun | Instructions::AddedToAPlainClaudeRun(_) => {}
    }
    if let Some(instructions_of_its_skills) = chosen
        .get("instructions_of_its_skills")
        .and_then(Value::as_str)
    {
        written(SKILLS_FILE, instructions_of_its_skills)?;
        claude
            .arg("--append-system-prompt-file")
            .arg(record.join(SKILLS_FILE));
    }
    let squire = chosen
        .get("squire")
        .and_then(Value::as_str)
        .ok_or("the launch has no squire")?;
    let prefix = names_of_squires_tools_inside_an_agent();
    let built_in_skills = texts(chosen, "built_in_skills");
    let skills_given_as_text = texts(chosen, "skills_given_as_text");
    let denies_commands = chosen
        .get("denied_commands")
        .and_then(Value::as_array)
        .is_some_and(|denied| !denied.is_empty());
    let denied_commands_file = record.join(DENIED_COMMANDS_FILE);
    if denies_commands {
        written(DENIED_COMMANDS_FILE, &chosen["denied_commands"].to_string())?;
    }
    let squires_own_hook = (launches_squire_agents
        || !built_in_skills.is_empty()
        || denies_commands)
        .then(|| {
        let mut matched = Vec::new();
        if launches_squire_agents {
            matched.extend(TOOLS_OF_CLAUDE_THAT_LAUNCH_AN_AGENT.map(str::to_owned));
            matched.push(name_in_the_session(&prefix, LAUNCH_WRITER.name));
        }
        if !built_in_skills.is_empty() {
            matched.push(TOOL_OF_CLAUDE_THAT_RUNS_A_SKILL.to_owned());
        }
        if denies_commands {
            matched.push(TOOL_OF_CLAUDE_THAT_RUNS_SHELL_COMMANDS.to_owned());
        }
        let mut command = format!(
            "'{squire}' hook --tools-start-with {prefix} --runs '{}' --inside-an-agent-squire-launched",
            as_a_shell_writes_it(runs_folder)
        );
        for (flag_of_the_hook, skills) in [
            ("--built-in-skills", &built_in_skills),
            ("--skills-given-as-text", &skills_given_as_text),
        ] {
            if !skills.is_empty() {
                command.push_str(&format!(" {flag_of_the_hook} {}", skills.join(",")));
            }
        }
        if denies_commands {
            command.push_str(&format!(
                " {FLAG_THAT_NAMES_THE_DENIED_COMMANDS} '{}'",
                as_a_shell_writes_it(&denied_commands_file)
            ));
        }
        json!({"matcher": matched.join("|"), "hooks": [{"type": "command", "command": command}]})
    });
    written(
        SETTINGS_FILE,
        &settings_an_agent_in_this_folder_runs_with(
            &folder_the_agent_runs_in,
            kind.runs_the_tool_hooks_of_a_session,
            squires_own_hook,
        )?
        .to_string(),
    )?;
    let mcp_servers_file = if launches_squire_agents {
        let arguments_of_the_server = ["tools", "--runs"]
            .into_iter()
            .map(|argument| json!(argument))
            .chain([
                json!(runs_folder),
                json!(FLAG_OF_THE_TOOLS_SERVED_INSIDE_AN_AGENT),
            ])
            .chain((!kind.changes_files).then(|| json!(FLAG_OF_THE_TOOLS_SERVED_TO_A_READER)))
            .chain(
                denies_commands
                    .then(|| {
                        [
                            json!(FLAG_THAT_NAMES_THE_DENIED_COMMANDS),
                            json!(denied_commands_file),
                        ]
                    })
                    .into_iter()
                    .flatten(),
            )
            .collect::<Vec<_>>();
        written(
            MCP_SERVER_OF_AN_AGENT_THAT_LAUNCHES_AGENTS_FILE,
            &json!({"mcpServers": {NAME_OF_SQUIRES_MCP_SERVER_INSIDE_AN_AGENT: {"command": squire, "args": arguments_of_the_server}}}).to_string(),
        )?;
        MCP_SERVER_OF_AN_AGENT_THAT_LAUNCHES_AGENTS_FILE
    } else {
        written(NO_MCP_SERVERS_FILE, NO_MCP_SERVERS)?;
        NO_MCP_SERVERS_FILE
    };
    claude.arg("--settings").arg(record.join(SETTINGS_FILE));
    let folders_it_reads = texts(chosen, "folders_it_reads");
    if !folders_it_reads.is_empty() {
        claude.arg("--add-dir").args(&folders_it_reads);
    }
    if let Some(permission_mode_of_the_session) = permission_mode_of_the_session {
        claude.args(["--permission-mode", permission_mode_of_the_session]);
    }
    claude
        .args(["--setting-sources", "", "--strict-mcp-config"])
        .arg("--mcp-config")
        .arg(record.join(mcp_servers_file))
        .args(["--tools", &texts(chosen, "tools").join(",")])
        .arg("--allowedTools")
        .args(texts(chosen, "run_without_asking"));
    for (flag_of_claude, field) in [
        ("--model", INPUT_THAT_SETS_THE_MODEL),
        ("--effort", INPUT_THAT_SETS_THE_EFFORT),
    ] {
        if let Some(value) = chosen.get(field).and_then(Value::as_str) {
            claude.args([flag_of_claude, value]);
        }
    }
    if kind.changes_files {
        claude.envs(COMPACTS_NEAR_100K_TOKENS_OF_CONTEXT);
    }
    claude
        .args(["--output-format", "json"])
        .current_dir(&folder_the_agent_runs_in)
        .stdout(report_file)
        .stderr(errors_file);
    let started = Instant::now();
    let agent =
        AgentAtWork::start(claude).map_err(|error| format!("claude cannot be started: {error}"))?;
    Ok(WatchedAgent {
        agent_id: agent_id.to_owned(),
        folder_of_its_record: record,
        agent,
        started,
        time_limit: Duration::from_secs(time_limit_minutes * 60),
        launched_by,
        list_price_usd_of_its_earlier_messages,
        _taking_a_message: taking_a_message,
        _locked_until_the_agent_ends: locked_until_the_agent_ends,
    })
}

impl WatchedAgent {
    fn until_it_ends(mut self) -> Result<(), String> {
        let why_it_was_stopped = loop {
            if self.agent.has_ended().map_err(|error| error.to_string())? {
                break None;
            }
            if self.started.elapsed() > self.time_limit {
                break Some(format!(
                    "the agent was stopped after {} minutes, its time limit",
                    self.time_limit.as_secs() / 60
                ));
            }
            if self
                .folder_of_its_record
                .join(FILE_THAT_ASKS_THE_WATCHER_TO_STOP_THE_AGENT)
                .exists()
            {
                break Some(WHY_AN_AGENT_STOPPED_ON_REQUEST.to_owned());
            }
            if self.launched_by.has_ended() {
                break Some(
                    "the agent was stopped because the session that launched it ended".to_owned(),
                );
            }
            thread::sleep(TIME_BETWEEN_LOOKS_AT_AN_AGENT);
        };
        if let Some(why_it_was_stopped) = &why_it_was_stopped {
            self.agent.stop_with_every_process_it_started();
            let _ = fs::write(
                self.folder_of_its_record.join(WHAT_CLAUDE_PRINTED_FILE),
                json!({
                    "is_error": why_it_was_stopped != WHY_AN_AGENT_STOPPED_ON_REQUEST,
                    "result": why_it_was_stopped,
                })
                .to_string(),
            );
        }
        let cost = match (
            list_price_usd_of_a_finished_run(&self.agent_id),
            &self.list_price_usd_of_its_earlier_messages,
        ) {
            (Ok(Some(list_price_usd_of_every_message)), Ok(list_price_usd_of_earlier_messages)) => {
                json!({"list_price_usd": list_price_usd_of_every_message - list_price_usd_of_earlier_messages})
            }
            (Ok(None), _) => json!({"list_price_usd": null}),
            (Err(why_not), _) => json!({"not_recorded": why_not}),
            (_, Err(why_not)) => json!({"not_recorded": why_not}),
        };
        fs::write(
            self.folder_of_its_record.join(COST_FILE),
            json!({
                "seconds": self.started.elapsed().as_secs(),
                "stopped": why_it_was_stopped,
                "cost": cost,
            })
            .to_string(),
        )
        .map_err(|error| format!("{COST_FILE} cannot be written: {error}"))
    }
}

pub fn report_once_an_agent_ended(runs_folder: &Path, agent_id: &str) -> Result<String, String> {
    let record_of_its_newest_message = record_of_the_newest_message(runs_folder, agent_id)?;
    until_the_agent_ends(&record_of_its_newest_message, agent_id)?;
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

pub fn stop_an_agent_at_work(runs_folder: &Path, agent_id: &str) -> Result<String, String> {
    let record_of_its_newest_message = record_of_the_newest_message(runs_folder, agent_id)?;
    let locked_while_the_agent_works =
        fs::File::open(record_of_its_newest_message.join(FILE_LOCKED_WHILE_THE_AGENT_WORKS))
            .map_err(|error| format!("the agent {agent_id} cannot be stopped: {error}"))?;
    match locked_while_the_agent_works.try_lock_shared() {
        Ok(()) => return Err(format!("the agent {agent_id} is not at work")),
        Err(fs::TryLockError::WouldBlock) => {}
        Err(fs::TryLockError::Error(error)) => {
            return Err(format!("the agent {agent_id} cannot be stopped: {error}"))
        }
    }
    fs::write(
        record_of_its_newest_message.join(FILE_THAT_ASKS_THE_WATCHER_TO_STOP_THE_AGENT),
        "",
    )
    .map_err(|error| format!("the agent {agent_id} cannot be asked to stop: {error}"))?;
    until_the_agent_ends(&record_of_its_newest_message, agent_id)?;
    let why_it_stopped = fs::read_to_string(record_of_its_newest_message.join(COST_FILE))
        .ok()
        .and_then(|record| serde_json::from_str::<Value>(&record).ok())
        .and_then(|record| {
            record
                .get("stopped")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    Ok(match why_it_stopped.as_deref() {
        Some(WHY_AN_AGENT_STOPPED_ON_REQUEST) => format!("The agent {agent_id} was stopped."),
        Some(why_it_stopped) => format!("The agent {agent_id} ended first: {why_it_stopped}."),
        None => format!("The agent {agent_id} ended on its own before it could be stopped."),
    })
}

fn record_of_the_newest_message(runs_folder: &Path, agent_id: &str) -> Result<PathBuf, String> {
    let folder_of_the_agent = folder_of_an_agent_squire_launched(runs_folder, agent_id)?;
    Ok(match later_messages_sent_to(&folder_of_the_agent)? {
        0 => folder_of_the_agent,
        later_messages => folder_of_the_agent.join(format!(
            "{LATER_MESSAGE_FOLDER_PREFIX}{}",
            NUMBER_OF_THE_FIRST_LATER_MESSAGE + later_messages - 1
        )),
    })
}

fn until_the_agent_ends(record_of_its_newest_message: &Path, agent_id: &str) -> Result<(), String> {
    fs::File::open(record_of_its_newest_message.join(FILE_LOCKED_WHILE_THE_AGENT_WORKS))
        .and_then(|locked_while_the_agent_works| locked_while_the_agent_works.lock_shared())
        .map_err(|error| format!("the end of the agent {agent_id} cannot be waited for: {error}"))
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

fn what_the_first_launch_of_an_earlier_agent_chose(
    runs_folder: &Path,
    agent_id: &str,
    kind_asked_for: &Kind,
    arguments: &Value,
    denied_by_the_launching_agent: &[DeniedCommand],
) -> Result<(PathBuf, Value), String> {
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
    let as_compared = |value: Option<&Value>| match value {
        None | Some(Value::Null) => Value::Null,
        Some(Value::Array(items)) if items.is_empty() => Value::Null,
        Some(Value::String(text)) => Value::String(text.trim().to_owned()),
        Some(other) => other.clone(),
    };
    for input in CHOICES_EVERY_LATER_MESSAGE_KEEPS {
        let given = as_compared(arguments.get(input));
        if given.is_null() {
            continue;
        }
        let first = as_compared(first_asked.pointer(&format!("/asked/{input}")));
        if given != first {
            return Err(format!("the agent {agent_id} was launched with {input} {first}, not {given}; leave {input} out to keep it"));
        }
    }
    let folder = first_asked
        .get("launched_from")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(no_such_agent)?;
    let mut chosen = match first_asked.get("chosen") {
        Some(chosen) => chosen.clone(),
        None => chosen_for_a_first_message(kind_asked_for, &json!({}), &folder, &[])?,
    };
    let denied_at_its_first_launch = commands_the_caller_denied(
        &json!({ INPUT_THAT_DENIES_COMMANDS: chosen.get("denied_commands") }),
    )?;
    chosen["denied_commands"] = as_recorded(&with_the_denied_commands_of_the_launching_agent(
        denied_by_the_launching_agent,
        denied_at_its_first_launch,
    ));
    Ok((folder, chosen))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_chosen(kind_asked_for: &str, arguments: Value) -> Option<String> {
        let kind = KINDS_SQUIRE_LAUNCHES
            .iter()
            .find(|kind| kind.asked_for_as == kind_asked_for)
            .unwrap();
        let chosen =
            chosen_for_a_first_message(kind, &arguments, &std::env::temp_dir(), &[]).unwrap();
        chosen["model"].as_str().map(str::to_owned)
    }

    #[test]
    fn a_builder_takes_its_model_from_the_launch_or_the_settings() {
        assert_eq!(model_chosen("builder", json!({})), None);
        assert_eq!(
            model_chosen("builder", json!({"model": "sonnet"})).as_deref(),
            Some("sonnet")
        );
        assert_eq!(model_chosen("spiker", json!({})), None);
        assert_eq!(model_chosen("explorer", json!({})), None);
    }
}
