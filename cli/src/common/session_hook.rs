use std::path::Path;

use serde_json::{json, Value};

use crate::common::denied_commands::{refusal_of, DeniedCommand};
use crate::common::launched_agent::{LAUNCH_READER, LAUNCH_WRITER};

pub const TOOLS_OF_CLAUDE_THAT_LAUNCH_AN_AGENT: [&str; 2] = ["Agent", "Task"];
pub const TOOL_OF_CLAUDE_THAT_RUNS_A_SKILL: &str = "Skill";
pub const TOOL_OF_CLAUDE_THAT_RUNS_SHELL_COMMANDS: &str = "Bash";
const KIND_CLAUDE_LAUNCHES_WHEN_NONE_IS_NAMED: &str = "general-purpose";
const AGENTS_BUILT_INTO_CLAUDE_THAT_SQUIRE_LAUNCHES_IN_THEIR_PLACE: [&str; 2] =
    ["Explore", KIND_CLAUDE_LAUNCHES_WHEN_NONE_IS_NAMED];
const MODE_IN_WHICH_A_SESSION_CHANGES_NO_FILES: &str = "plan";

pub struct WhereTheHookRuns<'a> {
    pub names_of_squires_tools_start_with: &'a str,
    pub inside_an_agent_squire_launched: bool,
    pub built_in_skills_the_launch_named: &'a [String],
    pub skills_given_as_text: &'a [String],
    pub denied_commands: &'a [DeniedCommand],
}

pub fn answer_to_a_tool_call_about_to_run(
    tool_call: &Value,
    where_it_runs: &WhereTheHookRuns,
) -> Option<Value> {
    why_the_tool_call_is_refused(tool_call, where_it_runs).map(refusal_because)
}

pub fn refusal_because(why: String) -> Value {
    json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "deny",
        "permissionDecisionReason": why,
    }})
}

pub fn name_in_the_session(names_of_squires_tools_start_with: &str, tool_name: &str) -> String {
    format!("{names_of_squires_tools_start_with}{tool_name}")
}

fn why_the_tool_call_is_refused(
    tool_call: &Value,
    where_it_runs: &WhereTheHookRuns,
) -> Option<String> {
    let names_of_squires_tools_start_with = where_it_runs.names_of_squires_tools_start_with;
    let tool = tool_call.get("tool_name").and_then(Value::as_str)?;
    let inputs = tool_call.get("tool_input");
    let input = |name: &str| inputs.and_then(|inputs| inputs.get(name));
    let reader = name_in_the_session(names_of_squires_tools_start_with, LAUNCH_READER.name);
    let writer = name_in_the_session(names_of_squires_tools_start_with, LAUNCH_WRITER.name);
    if where_it_runs.inside_an_agent_squire_launched {
        if tool == TOOL_OF_CLAUDE_THAT_RUNS_SHELL_COMMANDS {
            let shell_command = input("command").and_then(Value::as_str).unwrap_or("");
            let working_folder = tool_call.get("cwd").and_then(Value::as_str).unwrap_or("");
            if let Some(refusal) = refusal_of(
                shell_command,
                Path::new(working_folder),
                where_it_runs.denied_commands,
            ) {
                return Some(refusal);
            }
        }
        if TOOLS_OF_CLAUDE_THAT_LAUNCH_AN_AGENT.contains(&tool) {
            return Some(format!(
                "Inside an agent squire launched, every agent is a squire agent. Call {reader} for an agent that only reads ({}), or {writer}, if you have it, for one that changes files ({}), with the same description and prompt and the subagent_type that fits the job. If neither fits, stop and reply with one line: MISSING: an agent of that kind.",
                LAUNCH_READER.kind_names().join(", "),
                LAUNCH_WRITER.kind_names().join(", "),
            ));
        }
        if tool == TOOL_OF_CLAUDE_THAT_RUNS_A_SKILL {
            let skill = input("skill").and_then(Value::as_str).unwrap_or("");
            if where_it_runs
                .skills_given_as_text
                .iter()
                .any(|given| given == skill)
            {
                return Some(format!(
                    "The text of {skill} is already in your instructions, under '# Skill: {skill}'. Follow it there instead of invoking it."
                ));
            }
            let named = where_it_runs.built_in_skills_the_launch_named;
            if !named.iter().any(|named_skill| named_skill == skill) {
                return Some(format!(
                    "{skill} is not a skill your launch named ({}). Stop and reply with one line: MISSING: {skill}",
                    named.join(", ")
                ));
            }
        }
    }
    if TOOLS_OF_CLAUDE_THAT_LAUNCH_AN_AGENT.contains(&tool) {
        let asked_for = input("subagent_type")
            .and_then(Value::as_str)
            .unwrap_or(KIND_CLAUDE_LAUNCHES_WHEN_NONE_IS_NAMED);
        let squire_launches_it_instead =
            AGENTS_BUILT_INTO_CLAUDE_THAT_SQUIRE_LAUNCHES_IN_THEIR_PLACE.contains(&asked_for)
                || LAUNCH_READER.kind_names().contains(&asked_for)
                || LAUNCH_WRITER.kind_names().contains(&asked_for);
        let works_in_a_copy_of_the_repo_squire_cannot_make =
            input("isolation").is_some_and(|isolation| !isolation.is_null());
        if !squire_launches_it_instead || works_in_a_copy_of_the_repo_squire_cannot_make {
            return None;
        }
        return Some(format!(
            "In this session squire launches this agent. Call {reader} for an agent that only reads ({}), or {writer} for one that changes files ({}), with the same description and prompt and the subagent_type that fits the job. A job that needs more than these is yours to do yourself.",
            LAUNCH_READER.kind_names().join(", "),
            LAUNCH_WRITER.kind_names().join(", "),
        ));
    }
    let session_changes_no_files = tool_call.get("permission_mode").and_then(Value::as_str)
        == Some(MODE_IN_WHICH_A_SESSION_CHANGES_NO_FILES);
    if tool == writer && session_changes_no_files {
        return Some(format!(
            "{writer} launches agents that change files, which plan mode does not allow. Launch it after the plan is approved."
        ));
    }
    None
}
