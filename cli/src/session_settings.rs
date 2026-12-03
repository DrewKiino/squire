use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

const SETTINGS_OF_THE_PERSON_UNDER_HOME: &str = ".claude/settings.json";
const SETTINGS_FILES_OF_A_FOLDER: [&str; 2] =
    [".claude/settings.json", ".claude/settings.local.json"];
const HOOK_BEFORE_A_TOOL_CALL: &str = "PreToolUse";
const HOOKS_THAT_RUN_AROUND_A_TOOL_CALL: [&str; 2] = [HOOK_BEFORE_A_TOOL_CALL, "PostToolUse"];
const SETTINGS_THAT_CHOOSE_THE_MODEL: [&str; 3] = ["model", "effortLevel", "modelSettings"];
const PERMISSION_LISTS_THAT_ONLY_TAKE_AWAY: [&str; 2] = ["deny", "ask"];
const SETTING_THAT_ENABLES_PLUGINS: &str = "enabledPlugins";

fn settings_files_from_widest_to_narrowest(folder: &Path) -> Result<Vec<Value>, String> {
    let settings_of_the_person = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(SETTINGS_OF_THE_PERSON_UNDER_HOME));
    let mut settings_files = Vec::new();
    for settings_file in settings_of_the_person.into_iter().chain(
        SETTINGS_FILES_OF_A_FOLDER
            .iter()
            .map(|settings_file| folder.join(settings_file)),
    ) {
        let Ok(settings_text) = fs::read_to_string(&settings_file) else {
            continue;
        };
        settings_files.push(serde_json::from_str(&settings_text).map_err(|error| {
            format!(
                "{} cannot be read as JSON: {error}",
                settings_file.display()
            )
        })?);
    }
    Ok(settings_files)
}

pub fn plugins_enabled_in_this_folder(folder: &Path) -> Result<Vec<String>, String> {
    let mut enabled_or_not = Map::new();
    for settings in settings_files_from_widest_to_narrowest(folder)? {
        if let Some(Value::Object(plugins)) = settings.get(SETTING_THAT_ENABLES_PLUGINS) {
            enabled_or_not.extend(plugins.clone());
        }
    }
    Ok(enabled_or_not
        .into_iter()
        .filter(|(_, enabled)| enabled.as_bool() == Some(true))
        .map(|(plugin, _)| plugin)
        .collect())
}

pub fn settings_an_agent_in_this_folder_runs_with(
    folder: &Path,
    takes_the_tool_hooks: bool,
    squires_own_hook: Option<Value>,
) -> Result<Value, String> {
    let mut hooks_of_each_event =
        HOOKS_THAT_RUN_AROUND_A_TOOL_CALL.map(|hook_event| (hook_event, Vec::<Value>::new()));
    let mut rules_of_each_list =
        PERMISSION_LISTS_THAT_ONLY_TAKE_AWAY.map(|list| (list, Vec::<Value>::new()));
    let mut settings_of_the_agent = Map::new();
    for settings in settings_files_from_widest_to_narrowest(folder)? {
        for setting in SETTINGS_THAT_CHOOSE_THE_MODEL {
            if let Some(value) = settings.get(setting) {
                settings_of_the_agent.insert(setting.to_owned(), value.clone());
            }
        }
        for (hook_event, hooks_so_far) in &mut hooks_of_each_event {
            let hooks_of_this_file = settings
                .pointer(&format!("/hooks/{hook_event}"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            hooks_so_far.extend(hooks_of_this_file);
        }
        for (list, rules_so_far) in &mut rules_of_each_list {
            let rules_of_this_file = settings
                .pointer(&format!("/permissions/{list}"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            rules_so_far.extend(rules_of_this_file);
        }
    }
    let permission_rules = rules_of_each_list
        .into_iter()
        .filter(|(_, rules)| !rules.is_empty())
        .map(|(list, rules)| (list.to_owned(), Value::Array(rules)))
        .collect::<Map<String, Value>>();
    if !permission_rules.is_empty() {
        settings_of_the_agent.insert("permissions".to_owned(), Value::Object(permission_rules));
    }
    let mut tool_hooks = if takes_the_tool_hooks {
        hooks_of_each_event
            .into_iter()
            .map(|(hook_event, hooks)| (hook_event.to_owned(), Value::Array(hooks)))
            .collect::<Map<String, Value>>()
    } else {
        Map::new()
    };
    if let Some(squires_own_hook) = squires_own_hook {
        let hooks_before_a_tool_call = tool_hooks
            .entry(HOOK_BEFORE_A_TOOL_CALL)
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(hooks) = hooks_before_a_tool_call {
            hooks.push(squires_own_hook);
        }
    }
    if !tool_hooks.is_empty() {
        settings_of_the_agent.insert("hooks".to_owned(), Value::Object(tool_hooks));
    }
    Ok(Value::Object(settings_of_the_agent))
}
