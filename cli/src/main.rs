mod launched_agent;
mod permission_mode_handover;
mod run_cost;
mod session_hook;
mod session_settings;
mod tools_server;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::launched_agent::report_once_an_agent_ended;
use crate::permission_mode_handover::hand_over_the_permission_mode_of_the_session;
use crate::session_hook::answer_to_a_tool_call_about_to_run;
use crate::tools_server::serve_launch_agent;

const RUNS_FOLDER_UNDER_HOME: &str = ".squire/runs";

#[derive(Parser)]
#[command(
    name = "squire",
    version,
    about = "launches agents for a session with only what each one needs, and records what each one cost"
)]
struct Squire {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "serve launch_agent to a session over MCP on standard input and output")]
    Tools {
        #[arg(
            long,
            value_name = "FOLDER",
            help = "where the record of each launched agent goes, ~/.squire/runs when left out"
        )]
        runs: Option<PathBuf>,
    },
    #[command(
        about = "wait until an agent that was launched without waiting ends, then print its report"
    )]
    Report {
        #[arg(value_name = "AGENT_ID", help = "the id its launch returned")]
        agent_id: String,
        #[arg(
            long,
            value_name = "FOLDER",
            help = "where the record of each launched agent is, ~/.squire/runs when left out"
        )]
        runs: Option<PathBuf>,
    },
    #[command(
        about = "answer a session's PreToolUse hook: refuse a built-in launch of a kind squire launches, and a launch in plan mode of a kind that changes files; hand every other launch through squire the session's permission mode"
    )]
    Hook {
        #[arg(
            long,
            value_name = "TOOL_NAME",
            help = "the name launch_agent has in the session, such as mcp__plugin_squire_agents__launch_agent"
        )]
        launch_agent_is: String,
        #[arg(
            long,
            value_name = "FOLDER",
            help = "the runs folder of the squire serving launch_agent, ~/.squire/runs when left out"
        )]
        runs: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let outcome = match Squire::parse().command {
        Command::Tools { runs } => runs_folder_or_default(runs).map(|runs_folder| {
            serve_launch_agent(&runs_folder);
        }),
        Command::Report { agent_id, runs } => runs_folder_or_default(runs)
            .and_then(|runs_folder| report_once_an_agent_ended(&runs_folder, &agent_id))
            .map(|report| println!("{report}")),
        Command::Hook {
            launch_agent_is,
            runs,
        } => serde_json::from_reader::<_, serde_json::Value>(std::io::stdin().lock())
            .map_err(|error| format!("the hook's input cannot be read: {error}"))
            .and_then(|tool_call| {
                if let Some(refusal) =
                    answer_to_a_tool_call_about_to_run(&tool_call, &launch_agent_is)
                {
                    println!("{refusal}");
                    return Ok(());
                }
                let a_launch_through_squire = tool_call
                    .get("tool_name")
                    .and_then(serde_json::Value::as_str)
                    == Some(launch_agent_is.as_str());
                if !a_launch_through_squire {
                    return Ok(());
                }
                runs_folder_or_default(runs).and_then(|runs_folder| {
                    hand_over_the_permission_mode_of_the_session(&runs_folder, &tool_call)
                })
            }),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("squire: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn runs_folder_or_default(runs_folder: Option<PathBuf>) -> Result<PathBuf, String> {
    match runs_folder {
        Some(runs_folder) => Ok(runs_folder),
        None => std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(RUNS_FOLDER_UNDER_HOME))
            .ok_or_else(|| "HOME is not set, so name the folder with --runs".to_owned()),
    }
}
