mod denied_commands;
mod launched_agent;
mod named_skills;
mod permission_mode_handover;
mod process_tree;
mod run_cost;
mod session_hook;
mod session_settings;
mod tools_server;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::denied_commands::{commands_denied_in_file, DeniedCommand};
use crate::launched_agent::{
    report_once_an_agent_ended, stop_an_agent_at_work, watch_an_agent, LAUNCH_WRITER,
};
use crate::permission_mode_handover::hand_over_the_permission_mode_of_the_session;
use crate::session_hook::{
    answer_to_a_tool_call_about_to_run, name_in_the_session, refusal_because, WhereTheHookRuns,
};
use crate::tools_server::{serve_the_launch_tools, WhoTheToolsServe};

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
    #[command(
        about = "serve launch_reader and launch_writer to a session over MCP on standard input and output"
    )]
    Tools {
        #[arg(
            long,
            value_name = "FOLDER",
            help = "where the record of each launched agent goes, ~/.squire/runs when left out"
        )]
        runs: Option<PathBuf>,
        #[arg(
            long,
            help = "serve an agent squire launched: the agents it launches run no skills and launch no agents of their own"
        )]
        inside_an_agent_squire_launched: bool,
        #[arg(long, help = "serve launch_reader alone")]
        reads_only: bool,
        #[arg(
            long,
            value_name = "FILE",
            help = "the shell commands the launch of the agent served denied, a JSON list of {command, with, why}, which every agent it launches is denied too"
        )]
        denied_commands: Option<PathBuf>,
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
        about = "stop an agent at work with every process it started, wait until it has ended, and say so; its report then says it was stopped"
    )]
    Stop {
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
        about = "answer a PreToolUse hook: in a session, refuse a built-in launch of a kind squire launches and a launch_writer call in plan mode, and hand every other launch_writer call the session's permission mode; inside an agent squire launched, refuse every built-in Agent and Task call and every Skill call for a skill the launch did not name"
    )]
    Hook {
        #[arg(
            long,
            value_name = "PREFIX",
            help = "what the names of squire's tools start with in the session, such as mcp__plugin_squire_agents__"
        )]
        tools_start_with: String,
        #[arg(
            long,
            value_name = "FOLDER",
            help = "the runs folder of the squire serving the session's tools, ~/.squire/runs when left out"
        )]
        runs: Option<PathBuf>,
        #[arg(
            long,
            help = "the hook runs inside an agent squire launched: refuse every Agent and Task call, and every Skill call that names a skill the launch did not name"
        )]
        inside_an_agent_squire_launched: bool,
        #[arg(
            long,
            value_delimiter = ',',
            value_name = "SKILLS",
            help = "the built-in skills the launch named, the only ones a Skill call may run inside the agent"
        )]
        built_in_skills: Vec<String>,
        #[arg(
            long,
            value_delimiter = ',',
            value_name = "SKILLS",
            help = "the skills the launch gave as text, which a Skill call is told to follow where they are written"
        )]
        skills_given_as_text: Vec<String>,
        #[arg(
            long,
            value_name = "FILE",
            help = "the shell commands the launch denied, a JSON list of {command, with, why}, which a Bash call may not run inside the agent"
        )]
        denied_commands: Option<PathBuf>,
    },
    #[command(
        hide = true,
        about = "start one agent from the launch on standard input and stay with it until it ends, it runs out of time, or the session that launched it ends"
    )]
    Watch {
        #[arg(long, value_name = "FOLDER")]
        runs: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let outcome = match Squire::parse().command {
        Command::Tools {
            runs,
            inside_an_agent_squire_launched,
            reads_only,
            denied_commands,
        } => runs_folder_or_default(runs).and_then(|runs_folder| {
            serve_the_launch_tools(
                &runs_folder,
                &WhoTheToolsServe {
                    inside_an_agent_squire_launched,
                    reads_only,
                },
                &denied_commands_named_by(denied_commands)?,
            );
            Ok(())
        }),
        Command::Report { agent_id, runs } => runs_folder_or_default(runs)
            .and_then(|runs_folder| report_once_an_agent_ended(&runs_folder, &agent_id))
            .map(|report| println!("{report}")),
        Command::Stop { agent_id, runs } => runs_folder_or_default(runs)
            .and_then(|runs_folder| stop_an_agent_at_work(&runs_folder, &agent_id))
            .map(|what_happened| println!("{what_happened}")),
        Command::Watch { runs } => {
            runs_folder_or_default(runs).and_then(|runs_folder| watch_an_agent(&runs_folder))
        }
        Command::Hook {
            tools_start_with,
            runs,
            inside_an_agent_squire_launched,
            built_in_skills,
            skills_given_as_text,
            denied_commands,
        } => match denied_commands_named_by(denied_commands) {
            Err(why_not) => {
                println!(
                    "{}",
                    refusal_because(format!(
                        "refused: the denied commands of this launch cannot be read: {why_not}"
                    ))
                );
                Ok(())
            }
            Ok(denied_commands) => {
                serde_json::from_reader::<_, serde_json::Value>(std::io::stdin().lock())
                    .map_err(|error| format!("the hook's input cannot be read: {error}"))
                    .and_then(|tool_call| {
                        if let Some(refusal) = answer_to_a_tool_call_about_to_run(
                            &tool_call,
                            &WhereTheHookRuns {
                                names_of_squires_tools_start_with: &tools_start_with,
                                inside_an_agent_squire_launched,
                                built_in_skills_the_launch_named: &built_in_skills,
                                skills_given_as_text: &skills_given_as_text,
                                denied_commands: &denied_commands,
                            },
                        ) {
                            println!("{refusal}");
                            return Ok(());
                        }
                        let a_launch_of_an_agent_that_changes_files = tool_call
                            .get("tool_name")
                            .and_then(serde_json::Value::as_str)
                            == Some(
                                name_in_the_session(&tools_start_with, LAUNCH_WRITER.name).as_str(),
                            );
                        if !a_launch_of_an_agent_that_changes_files {
                            return Ok(());
                        }
                        runs_folder_or_default(runs).and_then(|runs_folder| {
                            hand_over_the_permission_mode_of_the_session(&runs_folder, &tool_call)
                        })
                    })
            }
        },
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("squire: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn denied_commands_named_by(file: Option<PathBuf>) -> Result<Vec<DeniedCommand>, String> {
    file.as_deref()
        .map(commands_denied_in_file)
        .unwrap_or(Ok(Vec::new()))
}

fn runs_folder_or_default(runs_folder: Option<PathBuf>) -> Result<PathBuf, String> {
    match runs_folder {
        Some(runs_folder) => Ok(runs_folder),
        None => std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(RUNS_FOLDER_UNDER_HOME))
            .ok_or_else(|| "HOME is not set, so name the folder with --runs".to_owned()),
    }
}
