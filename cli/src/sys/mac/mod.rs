mod claude;
mod home;
mod login;
mod paths;
mod process;
mod process_tree;
mod shell;

pub use claude::{claude_command, give_the_message};
pub use home::{home_folder, HOME_VARIABLE};
pub use login::{start_at_login, PROGRAM_ENDING};
pub use paths::{as_a_shell_writes_it, as_claude_names_it, below_home, path_from_a_shell};
pub use process::{
    keep_own_pipes_from_other_processes, start_apart_from_the_session, AgentAtWork,
    ProcessThatLaunched,
};
pub use shell::{
    as_shell_text, command_another_shell_runs, is_a_path, options_of_a_launcher, program_named_by,
    runs_without_a_shell, script_file_another_shell_runs,
};
