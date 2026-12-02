use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

const FOLDER_OF_HANDED_OVER_MODES: &str = "permission-modes-handed-over";
const KEY_OF_THE_TOOL_CALL_CLAUDE_SENDS: &str = "claudecode/toolUseId";

pub fn hand_over_the_permission_mode_of_the_session(
    runs_folder: &Path,
    tool_call: &Value,
) -> Result<(), String> {
    let (Some(tool_use_id), Some(permission_mode)) = (
        tool_call.get("tool_use_id").and_then(Value::as_str),
        tool_call.get("permission_mode").and_then(Value::as_str),
    ) else {
        return Ok(());
    };
    let handed_over = file_of_the_mode_handed_over_for(runs_folder, tool_use_id)?;
    if let Some(folder) = handed_over.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("{} cannot be made: {error}", folder.display()))?;
    }
    fs::write(&handed_over, permission_mode)
        .map_err(|error| format!("{} cannot be written: {error}", handed_over.display()))
}

pub fn permission_mode_handed_over_for_this_call(
    runs_folder: &Path,
    parameters_of_the_call: &Value,
) -> Option<String> {
    let tool_use_id = parameters_of_the_call
        .get("_meta")?
        .get(KEY_OF_THE_TOOL_CALL_CLAUDE_SENDS)?
        .as_str()?;
    let handed_over = file_of_the_mode_handed_over_for(runs_folder, tool_use_id).ok()?;
    let permission_mode = fs::read_to_string(&handed_over).ok()?;
    let _ = fs::remove_file(&handed_over);
    Some(permission_mode)
}

fn file_of_the_mode_handed_over_for(
    runs_folder: &Path,
    tool_use_id: &str,
) -> Result<PathBuf, String> {
    let id_names_one_file = !tool_use_id.is_empty()
        && tool_use_id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        });
    if !id_names_one_file {
        return Err(format!("{tool_use_id} is not a tool call id"));
    }
    Ok(runs_folder
        .join(FOLDER_OF_HANDED_OVER_MODES)
        .join(tool_use_id))
}
