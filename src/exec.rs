use crate::parser::CmdSpec;
use std::env;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Runs a pipeline of parsed commands, returning the last command's exit code.
pub fn run_pipeline(stages: &[CmdSpec]) -> i32 {
    if stages.is_empty() {
        return 0;
    }

    if stages.len() == 1 {
        return run_single(&stages[0]);
    }

    let mut prev_stdout: Option<std::process::ChildStdout> = None;
    let mut children: Vec<Child> = Vec::new();

    for (i, spec) in stages.iter().enumerate() {
        let is_last = i == stages.len() - 1;

        let stdin = match open_stdin(spec, prev_stdout.take()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("\x1b[31mpsh:\x1b[0m {}", e);
                cleanup_children(&mut children);
                return 1;
            }
        };

        let (stdout, stderr) = match open_outputs(spec, !is_last) {
            Ok(pair) => pair,
            Err(e) => {
                eprintln!("\x1b[31mpsh:\x1b[0m {}", e);
                cleanup_children(&mut children);
                return 1;
            }
        };

        match spawn_with_fallback(&spec.program, &spec.args, stdin, stdout, stderr) {
            Ok(mut child) => {
                if !is_last {
                    prev_stdout = child.stdout.take();
                }
                children.push(child);
            }
            Err(e) => {
                eprintln!("\x1b[31mpsh:\x1b[0m {} — {}", spec.program, e);
                cleanup_children(&mut children);
                return 127;
            }
        }
    }

    let mut last_code = 0;
    for mut child in children {
        if let Ok(status) = child.wait() {
            last_code = exit_code_from_status(status);
        }
    }
    last_code
}

fn cleanup_children(children: &mut [Child]) {
    for child in children {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn run_single(spec: &CmdSpec) -> i32 {
    let stdin = match open_stdin(spec, None) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("\x1b[31mpsh:\x1b[0m {}", e);
            return 1;
        }
    };
    let (stdout, stderr) = match open_outputs(spec, false) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("\x1b[31mpsh:\x1b[0m {}", e);
            return 1;
        }
    };

    match spawn_with_fallback(&spec.program, &spec.args, stdin, stdout, stderr) {
        Ok(mut child) => child
            .wait()
            .ok()
            .map(exit_code_from_status)
            .unwrap_or(1),
        Err(e) => {
            eprintln!("\x1b[31mpsh:\x1b[0m {} — {}", spec.program, e);
            127
        }
    }
}

fn exit_code_from_status(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128 + sig;
        }
    }
    1
}

fn open_stdin(spec: &CmdSpec, piped: Option<std::process::ChildStdout>) -> std::io::Result<Stdio> {
    if let Some(ref path) = spec.stdin_file {
        let file = File::open(path)?;
        return Ok(Stdio::from(file));
    }
    Ok(match piped {
        Some(out) => Stdio::from(out),
        None => Stdio::inherit(),
    })
}

fn open_outputs(spec: &CmdSpec, pipe_next: bool) -> std::io::Result<(Stdio, Stdio)> {
    let mut stdout_file_handle: Option<File> = None;

    let stdout = if let Some((ref path, append)) = spec.stdout_file {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)?;
        let cloned = file.try_clone()?;
        stdout_file_handle = Some(cloned);
        Stdio::from(file)
    } else if pipe_next {
        Stdio::piped()
    } else {
        Stdio::inherit()
    };

    let stderr = if spec.stderr_to_stdout {
        if let Some(handle) = stdout_file_handle {
            Stdio::from(handle)
        } else {
            Stdio::inherit()
        }
    } else if let Some((ref path, append)) = spec.stderr_file {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)?;
        Stdio::from(file)
    } else {
        Stdio::inherit()
    };

    Ok((stdout, stderr))
}

/// Resolves an executable on `PATH` (respecting `PATHEXT` on Windows).
pub fn find_in_path(cmd: &str) -> Option<PathBuf> {
    let direct = Path::new(cmd);
    if direct.components().count() > 1 {
        if direct.is_file() {
            return Some(direct.to_path_buf());
        }
        #[cfg(target_os = "windows")]
        for ext in windows_pathext() {
            let with_ext = PathBuf::from(format!("{}{}", cmd, ext));
            if with_ext.is_file() {
                return Some(with_ext);
            }
        }
        return None;
    }

    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(cmd);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(target_os = "windows")]
        for ext in windows_pathext() {
            let with_ext = dir.join(format!("{}{}", cmd, ext));
            if with_ext.is_file() {
                return Some(with_ext);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_pathext() -> Vec<String> {
    env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD;.PS1".to_string())
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect()
}

fn spawn_with_fallback(
    cmd: &str,
    args: &[String],
    stdin: Stdio,
    stdout: Stdio,
    stderr: Stdio,
) -> std::io::Result<Child> {
    #[cfg(target_os = "windows")]
    {
        let win_builtins = [
            "dir", "type", "copy", "move", "del", "ren", "mkdir", "rmdir", "ver", "set",
        ];
        if win_builtins.contains(&cmd.to_lowercase().as_str()) {
            return Command::new("cmd")
                .arg("/C")
                .arg(cmd)
                .args(args)
                .stdin(stdin)
                .stdout(stdout)
                .stderr(stderr)
                .spawn();
        }

        if let Some(resolved) = find_in_path(cmd) {
            let ext = resolved
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if ext == "cmd" || ext == "bat" {
                return Command::new("cmd")
                    .arg("/C")
                    .arg(&resolved)
                    .args(args)
                    .stdin(stdin)
                    .stdout(stdout)
                    .stderr(stderr)
                    .spawn();
            }
            if ext == "ps1" {
                return Command::new("powershell")
                    .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                    .arg(&resolved)
                    .args(args)
                    .stdin(stdin)
                    .stdout(stdout)
                    .stderr(stderr)
                    .spawn();
            }
            return Command::new(resolved)
                .args(args)
                .stdin(stdin)
                .stdout(stdout)
                .stderr(stderr)
                .spawn();
        }
    }

    Command::new(cmd)
        .args(args)
        .stdin(stdin)
        .stdout(stdout)
        .stderr(stderr)
        .spawn()
}
