mod launched_agent;
mod run_cost;
mod tool_hooks;
mod tools_server;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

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
}

fn main() -> ExitCode {
    let outcome = match Squire::parse().command {
        Command::Tools { runs } => runs_folder_or_default(runs).map(|runs_folder| {
            serve_launch_agent(&runs_folder);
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
