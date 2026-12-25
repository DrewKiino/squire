pub fn stop_with_every_process_it_started(root: u32) {
    let mut found = Vec::new();
    let mut to_visit = vec![root];
    while let Some(process) = to_visit.pop() {
        send(process, libc::SIGSTOP);
        found.push(process);
        to_visit.extend(children_of(process));
    }
    for process in found {
        send(process, libc::SIGKILL);
    }
}

fn send(process: u32, signal: libc::c_int) {
    if let Ok(process) = libc::pid_t::try_from(process) {
        unsafe {
            libc::kill(process, signal);
        }
    }
}

#[cfg(target_os = "macos")]
fn children_of(process: u32) -> Vec<u32> {
    use std::mem::size_of;
    const MOST_CHILDREN_READ: usize = 4096;
    let Ok(parent) = libc::pid_t::try_from(process) else {
        return Vec::new();
    };
    let mut children = vec![0 as libc::pid_t; MOST_CHILDREN_READ];
    let Ok(room_in_bytes) = libc::c_int::try_from(children.len() * size_of::<libc::pid_t>()) else {
        return Vec::new();
    };
    let count =
        unsafe { libc::proc_listchildpids(parent, children.as_mut_ptr().cast(), room_in_bytes) };
    let count = usize::try_from(count).unwrap_or(0).min(children.len());
    children[..count]
        .iter()
        .filter_map(|child| u32::try_from(*child).ok())
        .filter(|child| *child != 0)
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn children_of(process: u32) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .filter(|candidate| {
            std::fs::read_to_string(format!("/proc/{candidate}/stat"))
                .ok()
                .and_then(|stat| {
                    let after_the_name = &stat[stat.rfind(')')? + 1..];
                    after_the_name
                        .split_whitespace()
                        .nth(1)?
                        .parse::<u32>()
                        .ok()
                })
                == Some(process)
        })
        .collect()
}
