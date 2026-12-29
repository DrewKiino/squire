use std::fs;
use std::path::{Path, PathBuf};

use reeve::accounts::Accounts;
use reeve::default_places::usual_store_path;
use reeve::farm::have_a_transcript_read;

use crate::sys::{home_folder, HOME_VARIABLE};

const CLAUDE_FOLDER_VARIABLE: &str = "CLAUDE_CONFIG_DIR";
const CLAUDE_FOLDER_UNDER_HOME: &str = ".claude";
const TRANSCRIPTS_FOLDER_OF_A_CLAUDE_FOLDER: &str = "projects";

pub fn list_price_usd_of_a_finished_run(session_id: &str) -> Result<Option<f64>, String> {
    let transcript = transcript_of(session_id, &transcripts_folders()?)?;
    list_price_usd_from_reeve(&usual_store_path()?, &transcript, session_id)
}

fn list_price_usd_from_reeve(
    store_path: &Path,
    transcript: &Path,
    session_id: &str,
) -> Result<Option<f64>, String> {
    have_a_transcript_read(store_path, transcript)?;
    Accounts::open(store_path)?.list_price_usd_of_a_session(session_id)
}

fn transcripts_folders() -> Result<Vec<PathBuf>, String> {
    let folder_of_this_session = std::env::var_os(CLAUDE_FOLDER_VARIABLE).map(PathBuf::from);
    let usual_folder = home_folder()
        .map(|home| home.join(CLAUDE_FOLDER_UNDER_HOME))
        .ok_or_else(|| format!("{HOME_VARIABLE} is not set, so no transcript can be found"))?;
    Ok(folder_of_this_session
        .into_iter()
        .chain([usual_folder])
        .map(|claude_folder| claude_folder.join(TRANSCRIPTS_FOLDER_OF_A_CLAUDE_FOLDER))
        .collect())
}

fn transcript_of(session_id: &str, transcripts_folders: &[PathBuf]) -> Result<PathBuf, String> {
    let transcript_name = format!("{session_id}.jsonl");
    transcripts_folders
        .iter()
        .filter_map(|transcripts_folder| fs::read_dir(transcripts_folder).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|project_folder| project_folder.path().join(&transcript_name))
        .find(|transcript| transcript.is_file())
        .ok_or_else(|| format!("no transcript named {transcript_name} was found"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_in_a_second_claude_folder_is_priced_from_reeves_store() {
        let folder = std::env::temp_dir().join(format!("squire-run-cost-{}", std::process::id()));
        let first = folder.join("first/projects");
        let second = folder.join("second/projects");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(second.join("work")).unwrap();
        let session_id = "33333333-3333-4333-8333-333333333333";
        fs::write(
            second.join("work").join(format!("{session_id}.jsonl")),
            concat!(
                r#"{"type":"assistant","uuid":"a","timestamp":"2026-12-28T10:00:00.000Z","message":{"id":"m","model":"claude-opus-5-5","role":"assistant","content":[{"type":"text","text":"done"}],"usage":{"input_tokens":1000000,"output_tokens":0}}}"#,
                "\n"
            ),
        )
        .unwrap();
        let transcript = transcript_of(session_id, &[first, second]).unwrap();
        let store_path = folder.join("reeve.sqlite");
        let price = list_price_usd_from_reeve(&store_path, &transcript, session_id);
        let priced_again = list_price_usd_from_reeve(&store_path, &transcript, session_id);
        fs::remove_dir_all(&folder).unwrap();
        assert!(price.clone().unwrap().unwrap() > 0.0);
        assert_eq!(price, priced_again);
    }
}
