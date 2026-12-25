use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::sys::{
    as_shell_text, below_home, command_another_shell_runs, home_folder, is_a_path,
    options_of_a_launcher, path_from_a_shell, program_named_by, runs_without_a_shell,
    script_file_another_shell_runs,
};

pub const INPUT_THAT_DENIES_COMMANDS: &str = "deny";
const WORDS_THAT_SHAPE_A_COMMAND_AND_RUN_NOTHING: [&str; 14] = [
    "!", "{", "}", "if", "then", "else", "elif", "fi", "do", "done", "while", "until", "esac",
    "coproc",
];
const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "dash", "ksh", "fish"];
const SHELL_OPTIONS_WITH_A_VALUE: [&str; 6] = ["-o", "+o", "-O", "+O", "--rcfile", "--init-file"];
const OPTIONS_OF_FIND_THAT_RUN_A_COMMAND: [&str; 4] = ["-exec", "-execdir", "-ok", "-okdir"];
const COMMANDS_THAT_RUN_A_SCRIPT_IN_THE_SHELL: [&str; 2] = ["source", "."];
const BYTES_LOOKED_AT_FOR_A_ZERO_BYTE_THAT_MARKS_A_PROGRAM: usize = 8000;

#[derive(Clone, PartialEq)]
pub struct DeniedCommand {
    pub command: String,
    pub with: Option<String>,
    pub why: String,
}

impl DeniedCommand {
    fn refusal(&self) -> String {
        match &self.with {
            None => format!("refused: `{}` ({})", self.command, self.why),
            Some(with) => format!("refused: `{}` with `{with}` ({})", self.command, self.why),
        }
    }

    fn is_run_by(&self, run: &[String]) -> bool {
        let denied_words = words_of(&self.command);
        let (Some((program, leading_words)), Some((program_run, words_after_the_program))) =
            (denied_words.split_first(), run.split_first())
        else {
            return false;
        };
        if program_named_by(program_run) != program_named_by(program)
            || !leading_words_are(words_after_the_program, leading_words)
        {
            return false;
        }
        match &self.with {
            None => true,
            Some(with) => {
                let wanted = with_long_options_split_at_equals(&words_of(with));
                let given = with_long_options_split_at_equals(words_after_the_program);
                !wanted.is_empty() && given.windows(wanted.len()).any(|window| window == wanted)
            }
        }
    }
}

pub fn commands_the_caller_denied(arguments: &Value) -> Result<Vec<DeniedCommand>, String> {
    let rules = match arguments.get(INPUT_THAT_DENIES_COMMANDS) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(rules)) => rules,
        Some(_) => {
            return Err(format!(
                "{INPUT_THAT_DENIES_COMMANDS} is a list of {{command, with, why}}"
            ))
        }
    };
    rules
        .iter()
        .map(|rule| {
            let text = |field: &str| {
                rule.get(field)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
            };
            let command = text("command").ok_or_else(|| {
                format!("every rule in {INPUT_THAT_DENIES_COMMANDS} names a command")
            })?;
            if words_of(&command).is_empty() {
                return Err(format!(
                    "{command} in {INPUT_THAT_DENIES_COMMANDS} names no program"
                ));
            }
            let why = text("why").ok_or_else(|| {
                format!("the rule for {command} in {INPUT_THAT_DENIES_COMMANDS} says why")
            })?;
            let with = match rule.get("with") {
                None | Some(Value::Null) => None,
                Some(_) => Some(text("with").ok_or_else(|| {
                    format!("with, in the rule for {command}, is the words the command contains")
                })?),
            };
            Ok(DeniedCommand { command, with, why })
        })
        .collect()
}

pub fn with_the_denied_commands_of_the_launching_agent(
    of_the_launching_agent: &[DeniedCommand],
    of_this_launch: Vec<DeniedCommand>,
) -> Vec<DeniedCommand> {
    let mut denied = of_the_launching_agent.to_vec();
    for rule in of_this_launch {
        if !denied.contains(&rule) {
            denied.push(rule);
        }
    }
    denied
}

pub fn as_recorded(denied: &[DeniedCommand]) -> Value {
    Value::Array(
        denied
            .iter()
            .map(|rule| json!({"command": rule.command, "with": rule.with, "why": rule.why}))
            .collect(),
    )
}

pub fn commands_denied_in_file(file: &Path) -> Result<Vec<DeniedCommand>, String> {
    let rules: Value = fs::read_to_string(file)
        .map_err(|error| format!("{} cannot be read: {error}", file.display()))
        .and_then(|text| {
            serde_json::from_str(&text)
                .map_err(|error| format!("{} cannot be read as JSON: {error}", file.display()))
        })?;
    commands_the_caller_denied(&json!({ INPUT_THAT_DENIES_COMMANDS: rules }))
}

pub fn refusal_of(
    shell_command: &str,
    working_folder: &Path,
    denied: &[DeniedCommand],
) -> Option<String> {
    let mut found = ProgramsRun::default();
    found.in_script(shell_command, working_folder);
    denied
        .iter()
        .find(|rule| found.runs.iter().any(|run| rule.is_run_by(run)))
        .map(DeniedCommand::refusal)
}

fn leading_words_are(words: &[String], wanted: &[String]) -> bool {
    let mut at = 0;
    for wanted_word in wanted {
        let mut an_option_value_may_come_next = false;
        loop {
            let Some(word) = words.get(at) else {
                return false;
            };
            at += 1;
            if word == wanted_word {
                break;
            }
            if word.len() > 1 && word.starts_with('-') {
                an_option_value_may_come_next = word.len() == 2 && word != "--";
                continue;
            }
            if an_option_value_may_come_next {
                an_option_value_may_come_next = false;
                continue;
            }
            return false;
        }
    }
    true
}

fn with_long_options_split_at_equals(words: &[String]) -> Vec<String> {
    words
        .iter()
        .flat_map(|word| match word.split_once('=') {
            Some((option, value)) if option.starts_with("--") => {
                vec![option.to_owned(), value.to_owned()]
            }
            _ => vec![word.clone()],
        })
        .collect()
}

fn words_of(text: &str) -> Vec<String> {
    commands_in(text)
        .into_iter()
        .find(|command| !command.words.is_empty())
        .map(|command| command.words)
        .unwrap_or_default()
}

fn resolved(folder: &Path, written: &str) -> PathBuf {
    match (written, below_home(written)) {
        ("~", _) => home_folder().unwrap_or_default(),
        (_, Some(under_home)) => home_folder().unwrap_or_default().join(under_home),
        _ => folder.join(path_from_a_shell(written)),
    }
}

#[derive(Default)]
struct ProgramsRun {
    runs: Vec<Vec<String>>,
    scripts_read: HashSet<PathBuf>,
}

impl ProgramsRun {
    fn in_script(&mut self, script: &str, working_folder: &Path) {
        let mut folder = working_folder.to_path_buf();
        for command in commands_in(script) {
            if let [cd, to, ..] = command.words.as_slice() {
                if cd == "cd" && !to.starts_with('-') {
                    folder = resolved(&folder, to);
                }
            }
            self.in_one_command(&command.words, command.standard_input.as_deref(), &folder);
        }
    }

    fn in_script_file(&mut self, written: &str, folder: &Path, no_shell_is_named: bool) {
        let Ok(file) = fs::canonicalize(resolved(folder, written)) else {
            return;
        };
        if no_shell_is_named && !runs_without_a_shell(&file) {
            return;
        }
        if !self.scripts_read.insert(file.clone()) {
            return;
        }
        let mut start = [0u8; BYTES_LOOKED_AT_FOR_A_ZERO_BYTE_THAT_MARKS_A_PROGRAM];
        let starts_like_text = fs::File::open(&file)
            .and_then(|mut opened| opened.read(&mut start))
            .is_ok_and(|read| !start[..read].contains(&0));
        if let Some(text) = starts_like_text
            .then(|| fs::read_to_string(&file).ok())
            .flatten()
        {
            self.in_script(&as_shell_text(&file, text), folder);
        }
    }

    fn in_one_command(&mut self, words: &[String], standard_input: Option<&str>, folder: &Path) {
        let mut rest = words;
        let mut standard_input = standard_input;
        loop {
            rest = without_assignments(without_shaping_words(rest));
            let Some(first) = rest.first() else {
                return;
            };
            self.runs.push(rest.to_vec());
            let after = &rest[1..];
            let program = program_named_by(first);
            rest = match program.as_str() {
                "env" => without_assignments(after_options(after, &["-u", "-C", "-S", "-P"])),
                "command" => {
                    if after
                        .first()
                        .is_some_and(|word| word == "-v" || word == "-V")
                    {
                        return;
                    }
                    after_options(after, &[])
                }
                "exec" => after_options(after, &["-a"]),
                "nohup" | "builtin" | "noglob" => after,
                "time" => after_options(after, &[]),
                "nice" => after_options(after, &["-n"]),
                "caffeinate" => after_options(after, &["-t", "-w"]),
                "sudo" => without_assignments(after_options(
                    after,
                    &["-u", "-g", "-h", "-p", "-C", "-D", "-U", "-r", "-t", "-T"],
                )),
                "timeout" => after_options(after, &["-s", "-k"])
                    .get(1..)
                    .unwrap_or_default(),
                "xargs" => {
                    standard_input = None;
                    after_options(
                        after,
                        &[
                            "-I", "-L", "-n", "-P", "-d", "-E", "-s", "-a", "-J", "-R", "-S",
                        ],
                    )
                }
                "find" => {
                    for (at, word) in after.iter().enumerate() {
                        if OPTIONS_OF_FIND_THAT_RUN_A_COMMAND.contains(&word.as_str()) {
                            let command_of_find = after[at + 1..]
                                .iter()
                                .take_while(|word| *word != ";" && *word != "+")
                                .cloned()
                                .collect::<Vec<_>>();
                            self.in_one_command(&command_of_find, None, folder);
                        }
                    }
                    return;
                }
                shell if SHELLS.contains(&shell) => {
                    self.in_a_shell(after, standard_input, folder);
                    return;
                }
                script_runner
                    if COMMANDS_THAT_RUN_A_SCRIPT_IN_THE_SHELL.contains(&script_runner) =>
                {
                    if let Some(script) = after.first() {
                        self.in_script_file(script, folder, false);
                    }
                    return;
                }
                other => {
                    if let Some(options_with_a_value) = options_of_a_launcher(other) {
                        rest = after_options(after, options_with_a_value);
                        continue;
                    }
                    if let Some(script) = script_file_another_shell_runs(other, after) {
                        self.in_script_file(script, folder, false);
                        return;
                    }
                    if let Some(command) = command_another_shell_runs(other, after) {
                        self.in_script(&command, folder);
                        return;
                    }
                    if is_a_path(first) {
                        self.in_script_file(first, folder, true);
                    }
                    return;
                }
            };
        }
    }

    fn in_a_shell(&mut self, words: &[String], standard_input: Option<&str>, folder: &Path) {
        let mut reads_a_command_string = false;
        let mut at = 0;
        while let Some(word) = words.get(at) {
            if word == "--" {
                at += 1;
                break;
            }
            let is_an_option = word.len() > 1 && (word.starts_with('-') || word.starts_with('+'));
            if !is_an_option {
                break;
            }
            if !word.starts_with("--") && word.contains('c') {
                reads_a_command_string = true;
            }
            at += if SHELL_OPTIONS_WITH_A_VALUE.contains(&word.as_str()) {
                2
            } else {
                1
            };
        }
        match (reads_a_command_string, words.get(at), standard_input) {
            (true, Some(command_string), _) => self.in_script(command_string, folder),
            (false, Some(script), _) => self.in_script_file(script, folder, false),
            (false, None, Some(script)) => self.in_script(script, folder),
            _ => {}
        }
    }
}

fn after_options<'a>(words: &'a [String], options_with_a_value: &[&str]) -> &'a [String] {
    let mut at = 0;
    while let Some(word) = words.get(at) {
        if word == "--" {
            return &words[at + 1..];
        }
        if !(word.len() > 1 && word.starts_with('-')) {
            break;
        }
        at += if options_with_a_value.contains(&word.as_str()) {
            2
        } else {
            1
        };
    }
    words.get(at..).unwrap_or_default()
}

fn without_shaping_words(words: &[String]) -> &[String] {
    let shaping = words
        .iter()
        .take_while(|word| WORDS_THAT_SHAPE_A_COMMAND_AND_RUN_NOTHING.contains(&word.as_str()))
        .count();
    &words[shaping..]
}

fn without_assignments(words: &[String]) -> &[String] {
    let assignments = words
        .iter()
        .take_while(|word| is_an_assignment(word))
        .count();
    &words[assignments..]
}

fn is_an_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let name = name.strip_suffix('+').unwrap_or(name);
    let name = name.split_once('[').map_or(name, |(name, _)| name);
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|rest| rest.is_ascii_alphanumeric() || rest == '_')
}

#[derive(Default)]
struct Command {
    words: Vec<String>,
    standard_input: Option<String>,
}

#[derive(Clone, Copy)]
enum NextWord {
    OfTheCommand,
    WhereOutputOrInputGoes,
    EndOfTextThatFollows { tabs_stripped: bool },
    TextGivenAsInput,
}

struct HereDocument {
    ends_at_line: String,
    tabs_stripped: bool,
    of_command: usize,
}

fn commands_in(script: &str) -> Vec<Command> {
    let characters = script.chars().collect::<Vec<_>>();
    let mut reading = Reading {
        characters: &characters,
        at: 0,
        inside_substitutions: Vec::new(),
    };
    let mut commands = reading.commands_until(false);
    commands.append(&mut reading.inside_substitutions);
    commands
}

struct Reading<'a> {
    characters: &'a [char],
    at: usize,
    inside_substitutions: Vec<Command>,
}

struct CommandBeingRead {
    commands: Vec<Command>,
    current: Command,
    word: String,
    word_started: bool,
    next_word: NextWord,
    here_documents_waiting: Vec<HereDocument>,
}

impl CommandBeingRead {
    fn end_word(&mut self) {
        if !self.word_started {
            return;
        }
        let word = std::mem::take(&mut self.word);
        self.word_started = false;
        match std::mem::replace(&mut self.next_word, NextWord::OfTheCommand) {
            NextWord::OfTheCommand => self.current.words.push(word),
            NextWord::WhereOutputOrInputGoes => {}
            NextWord::EndOfTextThatFollows { tabs_stripped } => {
                self.here_documents_waiting.push(HereDocument {
                    ends_at_line: word,
                    tabs_stripped,
                    of_command: self.commands.len(),
                });
            }
            NextWord::TextGivenAsInput => self.current.standard_input = Some(word),
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        self.commands.push(std::mem::take(&mut self.current));
    }
}

impl Reading<'_> {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.characters.get(self.at + ahead).copied()
    }

    fn commands_until(&mut self, ends_at_closing_parenthesis: bool) -> Vec<Command> {
        let mut being_read = CommandBeingRead {
            commands: Vec::new(),
            current: Command::default(),
            word: String::new(),
            word_started: false,
            next_word: NextWord::OfTheCommand,
            here_documents_waiting: Vec::new(),
        };
        let mut parentheses_open = 0usize;
        while let Some(character) = self.peek(0) {
            match character {
                ' ' | '\t' => {
                    self.at += 1;
                    being_read.end_word();
                }
                '\n' => {
                    self.at += 1;
                    being_read.end_command();
                    self.read_here_documents(&mut being_read);
                }
                '\\' => {
                    if let Some(escaped) = self.peek(1).filter(|escaped| *escaped != '\n') {
                        being_read.word.push(escaped);
                        being_read.word_started = true;
                    }
                    self.at += 2;
                }
                '\'' => {
                    self.at += 1;
                    while let Some(quoted) = self.peek(0) {
                        self.at += 1;
                        if quoted == '\'' {
                            break;
                        }
                        being_read.word.push(quoted);
                    }
                    being_read.word_started = true;
                }
                '"' => {
                    self.at += 1;
                    self.read_double_quoted(&mut being_read.word);
                    being_read.word_started = true;
                }
                '`' => {
                    self.read_backquoted(&mut being_read.word);
                    being_read.word_started = true;
                }
                '$' => {
                    self.read_dollar(&mut being_read.word);
                    being_read.word_started = true;
                }
                '#' if !being_read.word_started => {
                    while self.peek(0).is_some_and(|commented| commented != '\n') {
                        self.at += 1;
                    }
                }
                ';' | '&' | '|' => {
                    being_read.end_command();
                    self.at += 1;
                    if self
                        .peek(0)
                        .is_some_and(|following| matches!(following, ';' | '&' | '|'))
                    {
                        self.at += 1;
                    }
                }
                '<' | '>' if self.peek(1) == Some('(') => {
                    self.at += 2;
                    let substituted = self.commands_until(true);
                    self.inside_substitutions.extend(substituted);
                    being_read.word.push_str("<(…)");
                    being_read.word_started = true;
                }
                '<' | '>' => {
                    let a_number_names_the_stream = being_read.word_started
                        && !being_read.word.is_empty()
                        && being_read.word.chars().all(|digit| digit.is_ascii_digit());
                    if a_number_names_the_stream {
                        being_read.word.clear();
                        being_read.word_started = false;
                    } else {
                        being_read.end_word();
                    }
                    being_read.next_word = self.read_redirection(character);
                }
                '(' => {
                    being_read.end_command();
                    self.at += 1;
                    parentheses_open += 1;
                }
                ')' => {
                    self.at += 1;
                    being_read.end_command();
                    if parentheses_open == 0 && ends_at_closing_parenthesis {
                        return being_read.commands;
                    }
                    parentheses_open = parentheses_open.saturating_sub(1);
                }
                plain => {
                    being_read.word.push(plain);
                    being_read.word_started = true;
                    self.at += 1;
                }
            }
        }
        being_read.end_command();
        being_read.commands
    }

    fn read_redirection(&mut self, first: char) -> NextWord {
        match (first, self.peek(1), self.peek(2)) {
            ('<', Some('<'), Some('<')) => {
                self.at += 3;
                NextWord::TextGivenAsInput
            }
            ('<', Some('<'), following) => {
                let tabs_stripped = following == Some('-');
                self.at += if tabs_stripped { 3 } else { 2 };
                NextWord::EndOfTextThatFollows { tabs_stripped }
            }
            ('<', Some('&' | '>'), _) | ('>', Some('>' | '&' | '|'), _) => {
                self.at += 2;
                NextWord::WhereOutputOrInputGoes
            }
            _ => {
                self.at += 1;
                NextWord::WhereOutputOrInputGoes
            }
        }
    }

    fn read_here_documents(&mut self, being_read: &mut CommandBeingRead) {
        for here_document in std::mem::take(&mut being_read.here_documents_waiting) {
            let mut text = String::new();
            while self.at < self.characters.len() {
                let line_starts = self.at;
                while self.peek(0).is_some_and(|character| character != '\n') {
                    self.at += 1;
                }
                let line = self.characters[line_starts..self.at]
                    .iter()
                    .collect::<String>();
                self.at += 1;
                let as_compared = if here_document.tabs_stripped {
                    line.trim_start_matches('\t')
                } else {
                    line.as_str()
                };
                if as_compared == here_document.ends_at_line {
                    break;
                }
                text.push_str(&line);
                text.push('\n');
            }
            if let Some(command) = being_read.commands.get_mut(here_document.of_command) {
                command.standard_input = Some(text);
            }
        }
    }

    fn read_double_quoted(&mut self, word: &mut String) {
        while let Some(character) = self.peek(0) {
            match character {
                '"' => {
                    self.at += 1;
                    return;
                }
                '\\' => {
                    match self.peek(1) {
                        Some('\n') => {}
                        Some(escaped @ ('$' | '`' | '"' | '\\')) => word.push(escaped),
                        Some(other) => {
                            word.push('\\');
                            word.push(other);
                        }
                        None => word.push('\\'),
                    }
                    self.at += 2;
                }
                '$' => self.read_dollar(word),
                '`' => self.read_backquoted(word),
                plain => {
                    word.push(plain);
                    self.at += 1;
                }
            }
        }
    }

    fn read_backquoted(&mut self, word: &mut String) {
        self.at += 1;
        let mut inside = String::new();
        while let Some(character) = self.peek(0) {
            self.at += 1;
            match character {
                '`' => break,
                '\\' if self.peek(0) == Some('`') => {
                    inside.push('`');
                    self.at += 1;
                }
                other => inside.push(other),
            }
        }
        self.inside_substitutions.extend(commands_in(&inside));
        word.push_str("`…`");
    }

    fn read_dollar(&mut self, word: &mut String) {
        match self.peek(1) {
            Some('(') => {
                self.at += 2;
                let substituted = self.commands_until(true);
                self.inside_substitutions.extend(substituted);
                word.push_str("$(…)");
            }
            Some('{') => {
                self.at += 2;
                let mut open = 1usize;
                while let Some(character) = self.peek(0) {
                    self.at += 1;
                    match character {
                        '{' => open += 1,
                        '}' => open -= 1,
                        _ => {}
                    }
                    if open == 0 {
                        break;
                    }
                }
                word.push_str("${…}");
            }
            Some('\'' | '"') => self.at += 1,
            _ => {
                word.push('$');
                self.at += 1;
            }
        }
    }
}
