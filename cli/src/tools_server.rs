use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{json, Value};

use crate::launched_agent::{
    agent_set_to_work, INPUT_THAT_NAMES_AN_EARLIER_AGENT, KINDS_SQUIRE_LAUNCHES,
};
use crate::permission_mode_handover::permission_mode_handed_over_for_this_call;

const SERVER_NAME: &str = "squire";
const TOOL_NAME: &str = "launch_agent";
const PROTOCOL_VERSION_WHEN_THE_CLIENT_NAMES_NONE: &str = "2025-06-18";
const JSON_RPC_VERSION: &str = "2.0";
const METHOD_NOT_FOUND: i64 = -32601;

pub fn serve_launch_agent(runs_folder: &Path) {
    let standard_output = Arc::new(Mutex::new(std::io::stdout()));
    let mut launches_under_way = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(request_id) = message.get("id").cloned() else {
            continue;
        };
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let parameters = message.get("params").cloned().unwrap_or(Value::Null);
        if method == "tools/call" {
            let runs_folder = runs_folder.to_owned();
            let standard_output = Arc::clone(&standard_output);
            launches_under_way.push(thread::spawn(move || {
                let arguments = parameters.get("arguments").cloned().unwrap_or(Value::Null);
                let permission_mode_of_the_session =
                    permission_mode_handed_over_for_this_call(&runs_folder, &parameters);
                answer_a_launch(
                    &runs_folder,
                    &arguments,
                    permission_mode_of_the_session.as_deref(),
                    |result| {
                        write_reply(
                            &standard_output,
                            &json!({"jsonrpc": JSON_RPC_VERSION, "id": request_id, "result": result}),
                        );
                    },
                );
            }));
            continue;
        }
        let reply = match answer_to(method, &parameters) {
            Some(result) => {
                json!({"jsonrpc": JSON_RPC_VERSION, "id": request_id, "result": result})
            }
            None => json!({
                "jsonrpc": JSON_RPC_VERSION,
                "id": request_id,
                "error": {"code": METHOD_NOT_FOUND, "message": format!("{method} is not a method here")}
            }),
        };
        write_reply(&standard_output, &reply);
    }
    for launch in launches_under_way {
        let _ = launch.join();
    }
}

fn answer_a_launch(
    runs_folder: &Path,
    arguments: &Value,
    permission_mode_of_the_session: Option<&str>,
    replied_with: impl FnOnce(Value),
) {
    let failed =
        |why_not: String| json!({"content": [{"type": "text", "text": why_not}], "isError": true});
    let said = |texts: [Option<String>; 2]| {
        let content = texts
            .into_iter()
            .flatten()
            .map(|text| json!({"type": "text", "text": text}))
            .collect::<Vec<_>>();
        json!({"content": content, "isError": false})
    };
    let agent_at_work =
        match agent_set_to_work(runs_folder, arguments, permission_mode_of_the_session) {
            Ok(agent_at_work) => agent_at_work,
            Err(why_not) => return replied_with(failed(why_not)),
        };
    let agent_id = agent_at_work.agent_id.clone();
    let how_to_send_it_another_message = agent_at_work.takes_more_messages().then(|| {
        format!("To send this agent another message once its report is in, call {TOOL_NAME} again with {INPUT_THAT_NAMES_AN_EARLIER_AGENT} set to {agent_id}.")
    });
    if agent_at_work.the_call_returns_before_it_ends() {
        let squire = std::env::current_exe()
            .map(|squire| squire.display().to_string())
            .unwrap_or_else(|_| SERVER_NAME.to_owned());
        replied_with(said([
            Some(format!(
                "The agent {agent_id} is at work, and this call did not wait for it to end. To get its report, run this command with the Bash tool and run_in_background set to true. It returns when the agent ends and prints the report: '{squire}' report {agent_id} --runs '{}'",
                runs_folder.display()
            )),
            how_to_send_it_another_message,
        ]));
        let _ = agent_at_work.report_when_it_ends();
        return;
    }
    replied_with(match agent_at_work.report_when_it_ends() {
        Ok(report) => said([Some(report), how_to_send_it_another_message]),
        Err(why_not) => failed(why_not),
    });
}

fn write_reply(standard_output: &Mutex<std::io::Stdout>, reply: &Value) {
    let mut standard_output = standard_output
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = writeln!(standard_output, "{reply}").and_then(|()| standard_output.flush());
}

fn what_the_tool_is_for() -> String {
    let what_each_kind_does = KINDS_SQUIRE_LAUNCHES
        .iter()
        .map(|kind| format!("{} {}.", kind.asked_for_as, kind.what_it_does))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "Launch an agent. Use it wherever instructions ask for one of these kinds of agent. The call returns the agent's final report unless the kind says otherwise. {what_each_kind_does} Agents that do not depend on each other can be launched in the same turn and run at the same time."
    )
}

fn answer_to(method: &str, parameters: &Value) -> Option<Value> {
    let kinds = KINDS_SQUIRE_LAUNCHES
        .iter()
        .map(|kind| kind.asked_for_as)
        .collect::<Vec<_>>();
    match method {
        "initialize" => Some(json!({
            "protocolVersion": parameters
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION_WHEN_THE_CLIENT_NAMES_NONE),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
            "instructions": what_the_tool_is_for(),
        })),
        "ping" => Some(json!({})),
        "tools/list" => Some(json!({"tools": [{
            "name": TOOL_NAME,
            "description": what_the_tool_is_for(),
            "annotations": {"readOnlyHint": true},
            "inputSchema": {
                "type": "object",
                "properties": {
                    "description": {"type": "string", "description": "A short (3-5 word) description of the task"},
                    "prompt": {"type": "string", "description": "The task for the agent to perform"},
                    "subagent_type": {"type": "string", "enum": kinds, "description": "The kind of agent to launch"},
                    INPUT_THAT_NAMES_AN_EARLIER_AGENT: {"type": "string", "description": "The id an earlier launch returned. The prompt then goes to that agent as its next message and no new agent is launched"}
                },
                "required": ["description", "prompt", "subagent_type"]
            }
        }]})),
        _ => None,
    }
}
