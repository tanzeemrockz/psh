use std::process::{Child, Command, Stdio};

/// Runs a single command or a pipeline (`cmd1 | cmd2 | ...`).
pub fn run_pipeline(line: &str) {
    let stages: Vec<&str> = line.split('|').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if stages.is_empty() {
        return;
    }

    if stages.len() == 1 {
        run_single(stages[0]);
        return;
    }

    let mut prev_stdout: Option<std::process::ChildStdout> = None;
    let mut children: Vec<Child> = Vec::new();

    for (i, stage) in stages.iter().enumerate() {
        let mut parts = stage.split_whitespace();
        let Some(cmd) = parts.next() else { continue };
        let args: Vec<&str> = parts.collect();

        let is_last = i == stages.len() - 1;
        let stdin = match prev_stdout.take() {
            Some(out) => Stdio::from(out),
            None => Stdio::inherit(),
        };
        let stdout = if is_last { Stdio::inherit() } else { Stdio::piped() };

        match spawn_with_fallback(cmd, &args, stdin, stdout) {
            Ok(mut child) => {
                if !is_last {
                    prev_stdout = child.stdout.take();
                }
                children.push(child);
            }
            Err(e) => {
                eprintln!("\x1b[31mpsh:\x1b[0m {} — {}", cmd, e);
                return;
            }
        }
    }

    for mut child in children {
        let _ = child.wait();
    }
}

fn run_single(stage: &str) {
    let mut parts = stage.split_whitespace();
    let Some(cmd) = parts.next() else { return };
    let args: Vec<&str> = parts.collect();

    match spawn_with_fallback(cmd, &args, Stdio::inherit(), Stdio::inherit()) {
        Ok(mut child) => {
            let _ = child.wait();
        }
        Err(e) => eprintln!("\x1b[31mpsh:\x1b[0m {} — {}", cmd, e),
    }
}

fn spawn_with_fallback(
    cmd: &str,
    args: &[&str],
    stdin: Stdio,
    stdout: Stdio,
) -> std::io::Result<Child> {
    // On Windows, try direct executable first; if not found, fall back to `cmd /C`.
    #[cfg(target_os = "windows")]
    {
        // Note: `Stdio` cannot be cloned, so we check if `cmd` is likely a Windows built-in or try direct first.
        let win_builtins = ["dir", "echo", "type", "copy", "move", "del", "ren", "mkdir", "rmdir", "ver", "set"];
        if win_builtins.contains(&cmd.to_lowercase().as_str()) {
            return Command::new("cmd")
                .arg("/C")
                .arg(cmd)
                .args(args)
                .stdin(stdin)
                .stdout(stdout)
                .spawn();
        }
    }

    Command::new(cmd)
        .args(args)
        .stdin(stdin)
        .stdout(stdout)
        .spawn()
}
