use std::env;
use std::path::Path;
use std::process::Command;

pub struct PromptParts {
    pub dir: String,
    pub git_branch: Option<String>,
    pub last_status: i32,
}

impl PromptParts {
    /// Uncolored prompt passed to `rustyline::readline` so cursor width is exact.
    pub fn plain(&self) -> String {
        let status_part = if self.last_status != 0 {
            format!("[{}] ", self.last_status)
        } else {
            String::new()
        };
        match &self.git_branch {
            Some(b) => format!("{}psh {} ({}) > ", status_part, self.dir, b),
            None => format!("{}psh {} > ", status_part, self.dir),
        }
    }

    /// Colored prompt returned by `Highlighter::highlight_prompt`.
    pub fn colored(&self) -> String {
        let status_part = if self.last_status != 0 {
            format!("\x1b[31m[{}]\x1b[0m ", self.last_status)
        } else {
            String::new()
        };
        match &self.git_branch {
            Some(b) => format!(
                "{}\x1b[36mpsh\x1b[0m \x1b[33m{}\x1b[0m \x1b[32m({})\x1b[0m \x1b[35m>\x1b[0m ",
                status_part, self.dir, b
            ),
            None => format!(
                "{}\x1b[36mpsh\x1b[0m \x1b[33m{}\x1b[0m \x1b[35m>\x1b[0m ",
                status_part, self.dir
            ),
        }
    }
}

/// Builds the current prompt parts (directory shortened with `~` + git branch/dirty status).
pub fn build_prompt_parts(last_status: i32) -> PromptParts {
    let dir = env::current_dir()
        .map(|p| shorten_home(&p))
        .unwrap_or_else(|_| String::from("?"));

    let git_branch = get_git_info();
    PromptParts {
        dir,
        git_branch,
        last_status,
    }
}

pub fn shorten_home(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rel) = path.strip_prefix(&home) {
            let rel_str = rel.display().to_string();
            return if rel_str.is_empty() {
                "~".to_string()
            } else {
                format!("~{}{}", std::path::MAIN_SEPARATOR, rel_str)
            };
        }
    }
    path.display().to_string()
}

fn get_git_info() -> Option<String> {
    let branch_out = Command::new("git")
        .args(["--no-optional-locks", "rev-parse", "--abbrev-ref", "HEAD"])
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
        .args(["--no-optional-locks", "status", "--porcelain"])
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shorten_home_safe() {
        if let Some(home) = dirs::home_dir() {
            assert_eq!(shorten_home(&home), "~");
            let sub = home.join("Desktop");
            assert!(shorten_home(&sub).starts_with("~"));
        }
    }
}
