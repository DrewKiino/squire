mod common;
mod sys;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::common::denied_commands::{commands_denied_in_file, DeniedCommand};
use crate::common::kept_sessions::{
    keep_a_chat, list_of_the_kept_chats, start_kept_chats, start_the_kept_chats_at_login,
    stop_keeping_a_chat, SquireFolders,
};
use crate::common::launched_agent::{
    report_once_an_agent_ended, stop_an_agent_at_work, watch_an_agent, LAUNCH_WRITER,
};
use crate::common::permission_mode_handover::hand_over_the_permission_mode_of_the_session;
use crate::common::session_hook::{
    answer_to_a_tool_call_about_to_run, name_in_the_session, refusal_because, WhereTheHookRuns,
};
use crate::common::tools_server::{serve_the_launch_tools, WhoTheToolsServe};
use crate::sys::{home_folder, keep_own_pipes_from_other_processes, HOME_VARIABLE};

const RUNS_FOLDER_UNDER_HOME: &str = ".squire/runs";
const SQUIRE_FOLDER_UNDER_HOME: &str = ".squire";
const CLAUDE_FOLDER_UNDER_HOME: &str = ".claude";
const CLAUDE_FOLDER_VARIABLE: &str = "CLAUDE_CONFIG_DIR";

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
        about = "keep Claude Code chats running in the background with Remote Control, and start them again at login"
    )]
    Sessions {
        #[command(subcommand)]
        command: SessionsCommand,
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

#[derive(Subcommand)]
enum SessionsCommand {
    #[command(about = "put a chat on the list and start it in the background with Remote Control")]
    Add {
        #[arg(
            value_name = "NAME",
            help = "what the chat is called on the list and on your phone"
        )]
        name: String,
        #[arg(
            value_name = "CHAT_ID",
            help = "the chat's Session ID, which /status shows inside the chat"
        )]
        chat_id: String,
        #[arg(
            long,
            value_name = "FOLDER",
            help = "the folder the chat runs in, one you trusted in Claude Code and not your home folder; the current folder when left out"
        )]
        folder: Option<PathBuf>,
    },
    #[command(about = "print each kept chat and whether it runs, is stopped or failed to start")]
    List,
    #[command(about = "start the kept chats that do not run, each tried once")]
    Start {
        #[arg(
            value_name = "NAME",
            help = "the one chat to start, all of them when left out"
        )]
        name: Option<String>,
    },
    #[command(about = "stop a chat and take it off the list; its conversation stays")]
    Remove {
        #[arg(value_name = "NAME")]
        name: String,
    },
    #[command(about = "start the kept chats at each login, on a Mac")]
    Install,
}

fn main() -> ExitCode {
    keep_own_pipes_from_other_processes();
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
        Command::Sessions { command } => squire_folders()
            .and_then(|folders| match command {
                SessionsCommand::Add {
                    name,
                    chat_id,
                    folder,
                } => keep_a_chat(
                    &folders,
                    &name,
                    &chat_id,
                    &folder.unwrap_or_else(|| PathBuf::from(".")),
                ),
                SessionsCommand::List => list_of_the_kept_chats(&folders),
                SessionsCommand::Start { name } => start_kept_chats(&folders, name.as_deref()),
                SessionsCommand::Remove { name } => stop_keeping_a_chat(&folders, &name),
                SessionsCommand::Install => start_the_kept_chats_at_login(&folders),
            })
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

fn squire_folders() -> Result<SquireFolders, String> {
    let home = home_folder().ok_or_else(|| format!("{HOME_VARIABLE} is not set"))?;
    Ok(SquireFolders {
        squire: home.join(SQUIRE_FOLDER_UNDER_HOME),
        claude: std::env::var_os(CLAUDE_FOLDER_VARIABLE)
            .map_or_else(|| home.join(CLAUDE_FOLDER_UNDER_HOME), PathBuf::from),
    })
}

fn denied_commands_named_by(file: Option<PathBuf>) -> Result<Vec<DeniedCommand>, String> {
    file.as_deref()
        .map(commands_denied_in_file)
        .unwrap_or(Ok(Vec::new()))
}

fn runs_folder_or_default(runs_folder: Option<PathBuf>) -> Result<PathBuf, String> {
    match runs_folder {
        Some(runs_folder) => Ok(runs_folder),
        None => home_folder()
            .map(|home| home.join(RUNS_FOLDER_UNDER_HOME))
            .ok_or_else(|| format!("{HOME_VARIABLE} is not set, so name the folder with --runs")),
    }
}
