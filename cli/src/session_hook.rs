use serde_json::{json, Value};

use crate::launched_agent::{LAUNCH_READER, LAUNCH_WRITER};

const TOOLS_OF_CLAUDE_THAT_LAUNCH_AN_AGENT: [&str; 2] = ["Agent", "Task"];
const KIND_CLAUDE_LAUNCHES_WHEN_NONE_IS_NAMED: &str = "general-purpose";
const AGENTS_BUILT_INTO_CLAUDE_THAT_SQUIRE_LAUNCHES_IN_THEIR_PLACE: [&str; 2] =
    ["Explore", KIND_CLAUDE_LAUNCHES_WHEN_NONE_IS_NAMED];
const MODE_IN_WHICH_A_SESSION_CHANGES_NO_FILES: &str = "plan";

pub fn answer_to_a_tool_call_about_to_run(
    tool_call: &Value,
    names_of_squires_tools_start_with: &str,
) -> Option<Value> {
    why_the_tool_call_is_refused(tool_call, names_of_squires_tools_start_with).map(|why| {
        json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": why,
        }})
    })
}

pub fn name_in_the_session(names_of_squires_tools_start_with: &str, tool_name: &str) -> String {
    format!("{names_of_squires_tools_start_with}{tool_name}")
}

fn why_the_tool_call_is_refused(
    tool_call: &Value,
    names_of_squires_tools_start_with: &str,
) -> Option<String> {
    let tool = tool_call.get("tool_name").and_then(Value::as_str)?;
    let inputs = tool_call.get("tool_input");
    let input = |name: &str| inputs.and_then(|inputs| inputs.get(name));
    let reader = name_in_the_session(names_of_squires_tools_start_with, LAUNCH_READER.name);
    let writer = name_in_the_session(names_of_squires_tools_start_with, LAUNCH_WRITER.name);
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
