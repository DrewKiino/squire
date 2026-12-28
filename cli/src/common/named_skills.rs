use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::common::session_settings::plugins_enabled_in_this_folder;
use crate::sys::{as_claude_names_it, home_folder, HOME_VARIABLE};

pub const INPUT_THAT_NAMES_THE_SKILLS: &str = "skills";
const SKILLS_FOLDER_OF_A_FOLDER: &str = ".claude/skills";
const SKILL_FILE: &str = "SKILL.md";
const INSTALLED_PLUGINS_UNDER_HOME: &str = ".claude/plugins/installed_plugins.json";
const MANIFEST_OF_A_PLUGIN: &str = ".claude-plugin/plugin.json";
const SKILLS_FOLDER_OF_A_PLUGIN: &str = "skills";
const SCOPE_OF_A_PLUGIN_INSTALLED_FOR_THE_PERSON: &str = "user";
const OPENING_OF_THE_FRONTMATTER: &str = "---\n";
const CLOSING_OF_THE_FRONTMATTER: &str = "\n---";
const LINE_THAT_LISTS_THE_TOOLS: &str = "allowed-tools:";
const COMMAND_TO_RUN_FIRST_OPENS: &str = "!`";
const COMMAND_TO_RUN_FIRST_CLOSES: char = '`';
const BETWEEN_A_PLUGIN_AND_ITS_SKILL: char = ':';
const WHEN_A_SKILL_NEEDS_SOMETHING_YOU_WERE_NOT_GIVEN: &str = "## When a skill needs something you were not given\n\nA skill above that tells you to invoke another skill above with the Skill tool is already given that skill: follow its text where it appears above instead of invoking it. If a skill tells you to use a tool you do not have, or a skill you were not given, or the Skill tool answers that a skill is unknown or refused, stop at once. Do nothing else and do the work no other way. Reply with one line: MISSING: <the tool or skill>.";

pub enum WhereTheSkillIs {
    OnDisk {
        folder: PathBuf,
        instructions: String,
    },
    BuiltIntoClaude,
}

pub struct Need {
    pub as_written: String,
    pub tool: String,
    pub narrowed: bool,
}

pub struct NamedSkill {
    pub name: String,
    pub is: WhereTheSkillIs,
    pub needs: Vec<Need>,
}

impl NamedSkill {
    pub fn is_built_into_claude(&self) -> bool {
        matches!(self.is, WhereTheSkillIs::BuiltIntoClaude)
    }
}

pub fn names_of(skills: &[NamedSkill], built_into_claude: bool) -> Vec<String> {
    skills
        .iter()
        .filter(|skill| skill.is_built_into_claude() == built_into_claude)
        .map(|skill| skill.name.clone())
        .collect()
}

pub fn skills_the_caller_named(
    arguments: &Value,
    launch_folder: &Path,
) -> Result<Vec<NamedSkill>, String> {
    let asked = match arguments.get(INPUT_THAT_NAMES_THE_SKILLS) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(asked) => asked
            .as_array()
            .ok_or("skills is a list of {name, tools}")?,
    };
    let mut named: Vec<NamedSkill> = Vec::new();
    for skill in asked {
        let name = skill
            .get("name")
            .and_then(Value::as_str)
            .ok_or("every skill in skills has a name")?;
        if !is_shaped_like_a_skill_name(name) {
            return Err(format!("{name} is not a skill name: lowercase letters, digits and -, with plugin: in front for a plugin's skill"));
        }
        if named.iter().any(|earlier| earlier.name == name) {
            return Err(format!("{name} is named twice in skills"));
        }
        let tools_from_the_caller = match skill.get("tools") {
            None | Some(Value::Null) => None,
            Some(tools) => Some(
                tools
                    .as_array()
                    .and_then(|tools| {
                        tools
                            .iter()
                            .map(|tool| tool.as_str().map(str::to_owned))
                            .collect::<Option<Vec<_>>>()
                    })
                    .ok_or_else(|| format!("the tools of {name} are a list of tool names"))?,
            ),
        };
        named.push(skill_named(name, tools_from_the_caller, launch_folder)?);
    }
    Ok(named)
}

pub fn instructions_for_the_agent(
    skills: &[NamedSkill],
    own_instructions_of_the_kind: Option<&str>,
) -> Option<String> {
    if skills.is_empty() {
        return own_instructions_of_the_kind.map(str::to_owned);
    }
    let mut parts = own_instructions_of_the_kind
        .map(str::to_owned)
        .into_iter()
        .chain(skills.iter().filter_map(|skill| match &skill.is {
            WhereTheSkillIs::OnDisk {
                folder,
                instructions,
            } => Some(format!(
                "# Skill: {}\n\nBase directory for this skill: {}\n\n{}",
                skill.name,
                folder.display(),
                instructions.trim()
            )),
            WhereTheSkillIs::BuiltIntoClaude => None,
        }))
        .collect::<Vec<_>>();
    let built_in = names_of(skills, true);
    if !built_in.is_empty() {
        parts.push(format!(
            "# Skills you run with the Skill tool\n\n{}",
            built_in.join(", ")
        ));
    }
    parts.push(WHEN_A_SKILL_NEEDS_SOMETHING_YOU_WERE_NOT_GIVEN.to_owned());
    Some(parts.join("\n\n"))
}

fn need_as_written(as_written: &str) -> Need {
    let as_written = as_written.trim();
    let tool = as_written.split('(').next().unwrap_or(as_written).trim();
    Need {
        as_written: as_written.to_owned(),
        tool: tool.to_owned(),
        narrowed: tool.len() < as_written.len(),
    }
}

fn is_shaped_like_a_skill_name(name: &str) -> bool {
    let part_is_a_name = |part: &str| {
        !part.is_empty()
            && !part.starts_with('-')
            && part.chars().all(|character| {
                character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
            })
    };
    match name.split_once(BETWEEN_A_PLUGIN_AND_ITS_SKILL) {
        Some((plugin, skill)) => part_is_a_name(plugin) && part_is_a_name(skill),
        None => part_is_a_name(name),
    }
}

fn skill_named(
    name: &str,
    tools_from_the_caller: Option<Vec<String>>,
    launch_folder: &Path,
) -> Result<NamedSkill, String> {
    let Some(skill_file) = where_the_skill_file_is(name, launch_folder)? else {
        let needs = tools_from_the_caller
            .ok_or_else(|| {
                format!("{name} is not a skill on disk, so it runs as a skill built into Claude Code, which has no allowed-tools line: pass the tools it uses as tools")
            })?
            .iter()
            .map(|tool| need_as_written(tool))
            .collect();
        return Ok(NamedSkill {
            name: name.to_owned(),
            is: WhereTheSkillIs::BuiltIntoClaude,
            needs,
        });
    };
    let text = fs::read_to_string(&skill_file)
        .map_err(|error| format!("{} cannot be read: {error}", skill_file.display()))?
        .replace("\r\n", "\n");
    let (frontmatter, body) = frontmatter_and_body(&text).ok_or_else(|| {
        format!(
            "{} has no frontmatter between --- lines",
            skill_file.display()
        )
    })?;
    let needs = match (tools_listed_in(frontmatter), tools_from_the_caller) {
        (Some(_), Some(_)) => Err(format!(
            "{name} lists its own allowed-tools in {}, so leave tools out for it",
            skill_file.display()
        )),
        (Some(listed), None) => Ok(listed),
        (None, Some(given)) => Ok(given),
        (None, None) => Err(format!(
            "{name} has no allowed-tools line in {}, so pass the tools it uses as tools",
            skill_file.display()
        )),
    }?;
    let folder = skill_file
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("{} has no folder", skill_file.display()))?;
    Ok(NamedSkill {
        name: name.to_owned(),
        is: WhereTheSkillIs::OnDisk {
            folder,
            instructions: with_commands_to_run_first_spelled_out(body),
        },
        needs: needs.iter().map(|tool| need_as_written(tool)).collect(),
    })
}

fn home() -> Result<PathBuf, String> {
    home_folder()
        .ok_or_else(|| format!("{HOME_VARIABLE} is not set, so squire cannot find your skills"))
}

fn where_the_skill_file_is(name: &str, launch_folder: &Path) -> Result<Option<PathBuf>, String> {
    if let Some((plugin, skill)) = name.split_once(BETWEEN_A_PLUGIN_AND_ITS_SKILL) {
        return skill_file_of_an_enabled_plugin(plugin, skill, launch_folder).map(Some);
    }
    let home = home()?;
    let mut found = [launch_folder, home.as_path()]
        .iter()
        .map(|folder| {
            folder
                .join(SKILLS_FOLDER_OF_A_FOLDER)
                .join(name)
                .join(SKILL_FILE)
        })
        .filter(|skill_file| skill_file.is_file())
        .filter_map(|skill_file| fs::canonicalize(skill_file).ok().map(as_claude_names_it))
        .collect::<Vec<_>>();
    found.dedup();
    match found.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(one.clone())),
        [first, second, ..] => Err(format!(
            "{name} is both {} and {}, so squire cannot tell which one you mean",
            first.display(),
            second.display()
        )),
    }
}

fn skill_file_of_an_enabled_plugin(
    plugin: &str,
    skill: &str,
    launch_folder: &Path,
) -> Result<PathBuf, String> {
    let installed_plugins_file = home()?.join(INSTALLED_PLUGINS_UNDER_HOME);
    let installed: Value = fs::read_to_string(&installed_plugins_file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .ok_or_else(|| {
            format!(
                "{} cannot be read, so no plugin skill can be found",
                installed_plugins_file.display()
            )
        })?;
    let mut folders_of_the_plugin = Vec::new();
    for enabled in plugins_enabled_in_this_folder(launch_folder)? {
        let Some(installs) = installed
            .get("plugins")
            .and_then(|plugins| plugins.get(&enabled))
            .and_then(Value::as_array)
        else {
            continue;
        };
        let install = installs
            .iter()
            .find(|install| {
                install
                    .get("projectPath")
                    .and_then(Value::as_str)
                    .map(Path::new)
                    == Some(launch_folder)
            })
            .or_else(|| {
                installs.iter().find(|install| {
                    install.get("scope").and_then(Value::as_str)
                        == Some(SCOPE_OF_A_PLUGIN_INSTALLED_FOR_THE_PERSON)
                })
            });
        let Some(folder) = install
            .and_then(|install| install.get("installPath"))
            .and_then(Value::as_str)
            .map(PathBuf::from)
        else {
            continue;
        };
        let name_of_the_plugin = fs::read_to_string(folder.join(MANIFEST_OF_A_PLUGIN))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|manifest| {
                manifest
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
        if name_of_the_plugin.as_deref() == Some(plugin) {
            folders_of_the_plugin.push(folder);
        }
    }
    let folder = match folders_of_the_plugin.as_slice() {
        [] => return Err(format!("no enabled plugin is named {plugin}")),
        [one] => one.clone(),
        many => {
            return Err(format!(
                "{plugin} names {} enabled plugins, so squire cannot tell which one you mean",
                many.len()
            ))
        }
    };
    let skill_file = folder
        .join(SKILLS_FOLDER_OF_A_PLUGIN)
        .join(skill)
        .join(SKILL_FILE);
    if skill_file.is_file() {
        Ok(skill_file)
    } else {
        Err(format!("the plugin {plugin} has no skill named {skill}"))
    }
}

fn frontmatter_and_body(text: &str) -> Option<(&str, &str)> {
    let after_the_opening = text.strip_prefix(OPENING_OF_THE_FRONTMATTER)?;
    let closing = after_the_opening.find(CLOSING_OF_THE_FRONTMATTER)?;
    let frontmatter = &after_the_opening[..closing];
    let after_the_closing = &after_the_opening[closing + CLOSING_OF_THE_FRONTMATTER.len()..];
    let body = after_the_closing
        .split_once('\n')
        .map_or("", |(_, body)| body);
    Some((frontmatter, body))
}

fn tools_listed_in(frontmatter: &str) -> Option<Vec<String>> {
    let mut lines = frontmatter.lines();
    while let Some(line) = lines.next() {
        let Some(value) = line.strip_prefix(LINE_THAT_LISTS_THE_TOOLS) else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            return Some(
                lines
                    .map_while(|line| line.trim_start().strip_prefix("- "))
                    .map(|tool| unquoted(tool.trim()).to_owned())
                    .collect(),
            );
        }
        let value = value
            .strip_prefix('[')
            .and_then(|inside| inside.strip_suffix(']'))
            .unwrap_or(value);
        return Some(
            split_at_commas_outside_parentheses(value)
                .into_iter()
                .map(|tool| unquoted(tool.trim()).to_owned())
                .filter(|tool| !tool.is_empty())
                .collect(),
        );
    }
    None
}

fn split_at_commas_outside_parentheses(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (index, character) in value.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&value[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&value[start..]);
    parts
}

fn unquoted(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|inside| inside.strip_suffix('"'))
        .or_else(|| {
            text.strip_prefix('\'')
                .and_then(|inside| inside.strip_suffix('\''))
        })
        .unwrap_or(text)
}

fn with_commands_to_run_first_spelled_out(body: &str) -> String {
    let mut spelled_out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(opening) = rest.find(COMMAND_TO_RUN_FIRST_OPENS) {
        let after_the_opening = &rest[opening + COMMAND_TO_RUN_FIRST_OPENS.len()..];
        let Some(closing) = after_the_opening.find(COMMAND_TO_RUN_FIRST_CLOSES) else {
            break;
        };
        spelled_out.push_str(&rest[..opening]);
        spelled_out.push_str(&format!(
            "[run this first, exactly as written, and use its output: `{}`]",
            &after_the_opening[..closing]
        ));
        rest = &after_the_opening[closing + 1..];
    }
    spelled_out.push_str(rest);
    spelled_out
}
