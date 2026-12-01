use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use reeve::accounts::Accounts;
use reeve::default_places::{store_path_when_none_is_named, transcripts_folder_when_none_is_named};
use reeve::parse_run::read_new_transcript_lines;
use reeve::store::Store;

static ONE_RUN_READ_INTO_THE_STORE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub fn list_price_usd_of_a_finished_run(session_id: &str) -> Result<Option<f64>, String> {
    let _one_at_a_time = ONE_RUN_READ_INTO_THE_STORE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let transcript = transcript_of(session_id, &transcripts_folder_when_none_is_named()?)?;
    let store_path = store_path_when_none_is_named()?;
    {
        let opened = Store::open(&store_path)?;
        read_new_transcript_lines(&opened.store, &[transcript])?;
    }
    Accounts::open(&store_path)?.list_price_usd_of_a_session(session_id)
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
