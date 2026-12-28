use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{json, Value};

use crate::common::denied_commands::{DeniedCommand, INPUT_THAT_DENIES_COMMANDS};
use crate::common::launched_agent::{
    launch, LaunchTool, DEFAULT_TIME_LIMIT_MINUTES, EFFORTS_CLAUDE_TAKES,
    INPUT_THAT_NAMES_AN_EARLIER_AGENT, INPUT_THAT_NAMES_THE_FOLDERS, INPUT_THAT_SETS_THE_EFFORT,
    INPUT_THAT_SETS_THE_MODEL, INPUT_THAT_SETS_THE_TIME_LIMIT, LAUNCH_TOOLS,
};
use crate::common::named_skills::INPUT_THAT_NAMES_THE_SKILLS;
use crate::common::permission_mode_handover::permission_mode_handed_over_for_this_call;
use crate::sys::as_a_shell_writes_it;

const SERVER_NAME: &str = "squire";
const PROTOCOL_VERSION_WHEN_THE_CLIENT_NAMES_NONE: &str = "2025-06-18";
const JSON_RPC_VERSION: &str = "2.0";
const METHOD_NOT_FOUND: i64 = -32601;

#[derive(Clone, Copy)]
pub struct WhoTheToolsServe {
    pub inside_an_agent_squire_launched: bool,
    pub reads_only: bool,
}

impl WhoTheToolsServe {
    fn tools(&self) -> impl Iterator<Item = &'static LaunchTool> + '_ {
        LAUNCH_TOOLS
            .iter()
            .copied()
            .filter(|tool| self.serves(tool))
    }

    fn serves(&self, tool: &LaunchTool) -> bool {
        !self.reads_only || tool.reads_only()
    }
}

pub fn serve_the_launch_tools(
    runs_folder: &Path,
    who: &WhoTheToolsServe,
    denied_by_the_agent_served: &[DeniedCommand],
) {
    let who = *who;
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
            let denied_by_the_agent_served = denied_by_the_agent_served.to_vec();
            let standard_output = Arc::clone(&standard_output);
            launches_under_way.push(thread::spawn(move || {
                let reply_with = |result: Value| {
                    write_reply(
                        &standard_output,
                        &json!({"jsonrpc": JSON_RPC_VERSION, "id": request_id, "result": result}),
                    );
                };
                let asked_for = parameters.get("name").and_then(Value::as_str).unwrap_or("");
                let Some(tool) = LaunchTool::named(asked_for) else {
                    return reply_with(failed(format!("squire has no tool named {asked_for}")));
                };
                if !who.serves(tool) {
                    return reply_with(failed(format!("squire has no tool named {asked_for} here")));
                }
                let arguments = parameters.get("arguments").cloned().unwrap_or(Value::Null);
                let names_skills = !matches!(
                    arguments.get(INPUT_THAT_NAMES_THE_SKILLS),
                    None | Some(Value::Null)
                );
                if who.inside_an_agent_squire_launched && names_skills {
                    return reply_with(failed("You are an agent squire launched, so the agents you launch run no skills and launch no agents of their own. Launch it again without skills.".to_owned()));
                }
                let permission_mode_of_the_session = if tool.reads_only() {
                    None
                } else {
                    permission_mode_handed_over_for_this_call(&runs_folder, &parameters)
                };
                reply_with(answer_a_launch(
                    &runs_folder,
                    tool,
                    &arguments,
                    permission_mode_of_the_session.as_deref(),
                    &denied_by_the_agent_served,
                ));
            }));
            continue;
        }
        let reply = match answer_to(method, &parameters, &who) {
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

fn failed(why_not: String) -> Value {
    json!({"content": [{"type": "text", "text": why_not}], "isError": true})
}

fn answer_a_launch(
    runs_folder: &Path,
    tool: &LaunchTool,
    arguments: &Value,
    permission_mode_of_the_session: Option<&str>,
    denied_by_the_agent_served: &[DeniedCommand],
) -> Value {
    let launched = match launch(
        runs_folder,
        tool,
        arguments,
        permission_mode_of_the_session,
        denied_by_the_agent_served,
    ) {
        Ok(launched) => launched,
        Err(why_not) => return failed(why_not),
    };
    let agent_id = launched.agent_id;
    let squire = std::env::current_exe()
        .map(|squire| as_a_shell_writes_it(&squire))
        .unwrap_or_else(|_| SERVER_NAME.to_owned());
    let runs_folder = as_a_shell_writes_it(runs_folder);
    let how_to_get_its_report = format!(
        "The agent {agent_id} is at work, and this call did not wait for it to end. To get its report, run this command with the Bash tool and run_in_background set to true. It returns when the agent ends and prints the report: '{squire}' report {agent_id} --runs '{runs_folder}'"
    );
    let how_to_stop_it = format!(
        "To stop it before it ends, with every process it started, run: '{squire}' stop {agent_id} --runs '{runs_folder}'"
    );
    let how_to_send_it_another_message = tool.takes_more_messages().then(|| {
        format!("To send this agent another message once its report is in, call {} again with {INPUT_THAT_NAMES_AN_EARLIER_AGENT} set to {agent_id}.", tool.name)
    });
    let content = [how_to_get_its_report, how_to_stop_it]
        .into_iter()
        .chain(how_to_send_it_another_message)
        .map(|text| json!({"type": "text", "text": text}))
        .collect::<Vec<_>>();
    json!({"content": content, "isError": false})
}

fn write_reply(standard_output: &Mutex<std::io::Stdout>, reply: &Value) {
    let mut standard_output = standard_output
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = writeln!(standard_output, "{reply}").and_then(|()| standard_output.flush());
}

fn what_the_tools_are_for(who: &WhoTheToolsServe) -> String {
    who.tools()
        .map(|tool| {
            format!(
                "{}: {}",
                tool.name,
                tool.what_it_is_for(!who.inside_an_agent_squire_launched)
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn description_of(tool: &LaunchTool, who: &WhoTheToolsServe) -> Value {
    let mut properties = json!({
        "description": {"type": "string", "description": "A short (3-5 word) description of the task"},
        "prompt": {"type": "string", "description": "The task for the agent to perform"},
        "subagent_type": {"type": "string", "enum": tool.kind_names(), "description": "The kind of agent to launch"},
        INPUT_THAT_SETS_THE_TIME_LIMIT: {"type": "integer", "minimum": 1, "description": format!("Minutes after which the agent is stopped, {DEFAULT_TIME_LIMIT_MINUTES} when left out")},
        INPUT_THAT_SETS_THE_MODEL: {"type": "string", "description": "The agent's model, such as sonnet or opus; your Claude Code settings choose when left out"},
        INPUT_THAT_SETS_THE_EFFORT: {"type": "string", "enum": EFFORTS_CLAUDE_TAKES, "description": "The agent's effort; your Claude Code settings choose when left out"},
    });
    if !who.inside_an_agent_squire_launched {
        properties[INPUT_THAT_NAMES_THE_SKILLS] = json!({"type": "array", "description": "Skills the agent runs; none when left out. The tool's description says how to name them", "items": {"type": "object", "properties": {"name": {"type": "string", "description": "The skill's name, such as commit, code-review or plugin:skill"}, "tools": {"type": "array", "items": {"type": "string"}, "description": "Every tool the skill uses, only for a skill whose SKILL.md has no allowed-tools line"}}, "required": ["name"]}});
    }
    properties[INPUT_THAT_DENIES_COMMANDS] = json!({"type": "array", "description": "Shell commands the agent may not run; none when left out. The tool's description says what is caught", "items": {"type": "object", "properties": {"command": {"type": "string", "description": "The program and its leading words, such as ssh or git push"}, "with": {"type": "string", "description": "Words the command must also contain to be refused, such as --machine hela"}, "why": {"type": "string", "description": "Why it is refused and what to do instead, shown to the agent"}}, "required": ["command", "why"]}});
    if tool.reads_only() {
        properties[INPUT_THAT_NAMES_THE_FOLDERS] = json!({"type": "array", "items": {"type": "string"}, "description": "Absolute paths of the folders outside this session's folder the agent reads or runs git in, such as another clone or worktree"});
    }
    if tool.takes_more_messages() {
        properties[INPUT_THAT_NAMES_AN_EARLIER_AGENT] = json!({"type": "string", "description": "The id an earlier launch returned. The prompt then goes to that agent as its next message and no new agent is launched"});
    }
    json!({
        "name": tool.name,
        "description": tool.what_it_is_for(!who.inside_an_agent_squire_launched),
        "annotations": {"readOnlyHint": tool.reads_only()},
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": ["description", "prompt", "subagent_type"]
        }
    })
}

fn answer_to(method: &str, parameters: &Value, who: &WhoTheToolsServe) -> Option<Value> {
    match method {
        "initialize" => Some(json!({
            "protocolVersion": parameters
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION_WHEN_THE_CLIENT_NAMES_NONE),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
            "instructions": what_the_tools_are_for(who),
        })),
        "ping" => Some(json!({})),
        "tools/list" => Some(json!({
            "tools": who.tools().map(|tool| description_of(tool, who)).collect::<Vec<_>>()
        })),
        _ => None,
    }
}
