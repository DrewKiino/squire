use std::fs;
use std::path::{Path, PathBuf};

use reeve::accounts::Accounts;
use reeve::parse_run::read_new_transcript_lines;
use reeve::store::Store;

use crate::sys::{home_folder, HOME_VARIABLE};

const FILE_LOCKED_WHILE_A_RUN_IS_READ_INTO_THE_STORE: &str = "reading-a-run-into-reeve.lock";
const TRANSCRIPTS_FOLDER_UNDER_HOME: &str = ".claude/projects";
const SQUIRES_OWN_REEVE_STORE_BESIDE_THE_RUNS_FOLDER: &str = "reeve.sqlite";

pub fn list_price_usd_of_a_finished_run(
    runs_folder: &Path,
    session_id: &str,
) -> Result<Option<f64>, String> {
    let _one_at_a_time =
        fs::File::create(runs_folder.join(FILE_LOCKED_WHILE_A_RUN_IS_READ_INTO_THE_STORE))
            .and_then(|file| file.lock().map(|()| file))
            .map_err(|error| {
                format!(
                    "{FILE_LOCKED_WHILE_A_RUN_IS_READ_INTO_THE_STORE} cannot be locked: {error}"
                )
            })?;
    let transcript = transcript_of(session_id, &transcripts_folder()?)?;
    let store_path = runs_folder
        .parent()
        .map(|squire_folder| squire_folder.join(SQUIRES_OWN_REEVE_STORE_BESIDE_THE_RUNS_FOLDER))
        .ok_or_else(|| {
            format!(
                "{} has no folder above it to keep squire's reeve store in",
                runs_folder.display()
            )
        })?;
    {
        let opened = Store::open(&store_path)?;
        read_new_transcript_lines(&opened.store, &[transcript])?;
    }
    Accounts::open(&store_path)?.list_price_usd_of_a_session(session_id)
}

fn transcripts_folder() -> Result<PathBuf, String> {
    home_folder()
        .map(|home| home.join(TRANSCRIPTS_FOLDER_UNDER_HOME))
        .ok_or_else(|| format!("{HOME_VARIABLE} is not set, so no transcript can be found"))
}

fn transcript_of(session_id: &str, transcripts_folder: &Path) -> Result<PathBuf, String> {
    let transcript_name = format!("{session_id}.jsonl");
    fs::read_dir(transcripts_folder)
        .map_err(|error| format!("{} cannot be listed: {error}", transcripts_folder.display()))?
        .filter_map(Result::ok)
        .map(|project_folder| project_folder.path().join(&transcript_name))
        .find(|transcript| transcript.is_file())
        .ok_or_else(|| format!("no transcript named {transcript_name} was found"))
}
