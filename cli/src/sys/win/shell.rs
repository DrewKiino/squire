use std::io::Read;
use std::path::Path;

const PROGRAM_EXTENSIONS: [&str; 4] = [".exe", ".com", ".cmd", ".bat"];
const SCRIPT_EXTENSIONS_OF_OTHER_SHELLS: [&str; 3] = ["cmd", "bat", "ps1"];
const OPENING_OF_A_SCRIPT_A_SHELL_RUNS: [u8; 2] = *b"#!";
const LAUNCHERS_AND_THEIR_OPTIONS_WITH_A_VALUE: [(&str, &[&str]); 2] = [
    ("winpty", &[]),
    ("wsl", &["-d", "--distribution", "-u", "--user", "--cd"]),
];
const COMMAND_PROMPT: &str = "cmd";
const OPTIONS_OF_THE_COMMAND_PROMPT_THAT_RUN_THE_REST: [&str; 4] = ["/c", "//c", "/k", "//k"];
const POWERSHELL_SCRIPT_ENDING: &str = ".ps1";
const POWERSHELLS: [&str; 2] = ["powershell", "pwsh"];
const OPTIONS_OF_POWERSHELL_THAT_RUN_THE_REST: [&str; 2] = ["-command", "-c"];
const OPTIONS_OF_POWERSHELL_THAT_RUN_A_FILE: [&str; 2] = ["-file", "-f"];
const OPTIONS_OF_POWERSHELL_WITH_A_VALUE: [&str; 6] = [
    "-executionpolicy",
    "-ep",
    "-ex",
    "-workingdirectory",
    "-windowstyle",
    "-w",
];

pub fn program_named_by(word: &str) -> String {
    let program = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_ascii_lowercase();
    PROGRAM_EXTENSIONS
        .iter()
        .find_map(|extension| program.strip_suffix(extension))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or(program)
}

pub fn is_a_path(word: &str) -> bool {
    word.contains(['/', '\\']) || is_a_script_of_another_shell(Path::new(word))
}

pub fn runs_without_a_shell(file: &Path) -> bool {
    let mut opening = [0u8; 2];
    is_a_script_of_another_shell(file)
        || std::fs::File::open(file)
            .and_then(|mut opened| opened.read_exact(&mut opening))
            .is_ok_and(|()| opening == OPENING_OF_A_SCRIPT_A_SHELL_RUNS)
}

pub fn as_shell_text(file: &Path, text: String) -> String {
    let text = text.replace("\r\n", "\n");
    if is_a_script_of_another_shell(file) {
        as_a_shell_would_write(&text)
    } else {
        text
    }
}

pub fn options_of_a_launcher(program: &str) -> Option<&'static [&'static str]> {
    LAUNCHERS_AND_THEIR_OPTIONS_WITH_A_VALUE
        .iter()
        .find(|(launcher, _)| *launcher == program)
        .map(|(_, options)| *options)
}

pub fn command_another_shell_runs(program: &str, words: &[String]) -> Option<String> {
    let run_by_it = if program == COMMAND_PROMPT {
        let at = words
            .iter()
            .position(|word| is_one_of(&OPTIONS_OF_THE_COMMAND_PROMPT_THAT_RUN_THE_REST, word))?;
        &words[at + 1..]
    } else {
        let given = given_to_powershell(program, words)?;
        match given.split_first()? {
            (first, _) if is_a_powershell_script(first) => return None,
            (first, rest) if is_one_of(&OPTIONS_OF_POWERSHELL_THAT_RUN_THE_REST, first) => rest,
            _ => given,
        }
    };
    Some(as_a_shell_would_write(&run_by_it.join(" ")))
}

pub fn script_file_another_shell_runs<'a>(program: &str, words: &'a [String]) -> Option<&'a str> {
    given_to_powershell(program, words)?
        .first()
        .map(String::as_str)
        .filter(|first| is_a_powershell_script(first))
}

fn given_to_powershell<'a>(program: &str, words: &'a [String]) -> Option<&'a [String]> {
    if !POWERSHELLS.contains(&program) {
        return None;
    }
    let mut at = 0;
    while let Some(word) = words.get(at) {
        if is_one_of(&OPTIONS_OF_POWERSHELL_THAT_RUN_A_FILE, word) {
            return words.get(at + 1..);
        }
        if !word.starts_with('-') || is_one_of(&OPTIONS_OF_POWERSHELL_THAT_RUN_THE_REST, word) {
            return words.get(at..);
        }
        at += if is_one_of(&OPTIONS_OF_POWERSHELL_WITH_A_VALUE, word) {
            2
        } else {
            1
        };
    }
    None
}

fn is_one_of(options: &[&str], word: &str) -> bool {
    options
        .iter()
        .any(|option| option.eq_ignore_ascii_case(word))
}

fn is_a_powershell_script(word: &str) -> bool {
    word.to_ascii_lowercase()
        .ends_with(POWERSHELL_SCRIPT_ENDING)
}

fn is_a_script_of_another_shell(file: &Path) -> bool {
    file.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            SCRIPT_EXTENSIONS_OF_OTHER_SHELLS
                .iter()
                .any(|script| script.eq_ignore_ascii_case(extension))
        })
}

fn as_a_shell_would_write(text: &str) -> String {
    text.replace('\\', "/")
        .lines()
        .map(|line| line.trim_start().trim_start_matches('@'))
        .collect::<Vec<_>>()
        .join("\n")
}
