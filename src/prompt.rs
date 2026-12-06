use std::env;
use std::process::Command;

/// Builds a zsh-style prompt: `psh <dir> (<git-branch>*) > `
pub fn build_prompt() -> String {
    let dir = env::current_dir()
        .map(|p| shorten_home(&p.display().to_string()))
        .unwrap_or_else(|_| String::from("?"));

    let git_info = get_git_info()
        .map(|b| format!(" \x1b[32m({})\x1b[0m", b))
        .unwrap_or_default();

    format!("\x1b[36mpsh\x1b[0m \x1b[33m{}\x1b[0m{} \x1b[35m>\x1b[0m ", dir, git_info)
}

fn shorten_home(path: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        let home_str = home.display().to_string();
        if path.starts_with(&home_str) {
            return path.replacen(&home_str, "~", 1);
        }
    }
    path.to_string()
}

fn get_git_info() -> Option<String> {
    let branch_out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;

    if !branch_out.status.success() {
        return None;
    }

    let branch = String::from_utf8_lossy(&branch_out.stdout).trim().to_string();
    if branch.is_empty() {
        return None;
    }

    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .ok()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);

    if dirty {
        Some(format!("{}*", branch))
    } else {
        Some(branch)
    }
}
