use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub fn rc_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".pshrc"))
}

pub fn history_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".psh_history"))
}

/// Ensures `~/.pshrc` exists and returns its lines for execution.
pub fn ensure_rc_file() -> Option<PathBuf> {
    let path = rc_path()?;
    if !path.exists() {
        let starter = "# Pulse Shell (psh) config\n# Example: alias gs='git status'\n# Example: export EDITOR=code\n";
        let _ = fs::write(&path, starter);
    }
    Some(path)
}

/// Parses `alias name=value` or `alias name='value'` / `alias name="value"`.
/// Strips only a single matching outer pair of quotes so inner quotes stay intact.
pub fn parse_alias_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("alias ")?.trim();
    let (name, raw_val) = rest.split_once('=')?;
    let name = name.trim().to_string();
    let val = raw_val.trim();
    let unquoted = if (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        || (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
    {
        &val[1..val.len() - 1]
    } else {
        val
    };
    if name.is_empty() {
        return None;
    }
    Some((name, unquoted.to_string()))
}

/// Expands the first token of a command if it matches an alias.
pub fn expand_alias(input: &str, aliases: &HashMap<String, String>) -> String {
    let mut parts = input.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("");
    if let Some(expansion) = aliases.get(first) {
        match parts.next() {
            Some(rest) => format!("{} {}", expansion, rest),
            None => expansion.clone(),
        }
    } else {
        input.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_alias_line_preserves_inner_quotes() {
        assert_eq!(
            parse_alias_line(r#"alias gc='git commit -m "wip"'"#),
            Some(("gc".to_string(), r#"git commit -m "wip""#.to_string()))
        );
        assert_eq!(
            parse_alias_line("alias ll=dir"),
            Some(("ll".to_string(), "dir".to_string()))
        );
    }

    #[test]
    fn test_expand_alias() {
        let mut map = HashMap::new();
        map.insert("gs".to_string(), "git status".to_string());
        assert_eq!(expand_alias("gs -s", &map), "git status -s");
        assert_eq!(expand_alias("ls", &map), "ls");
    }
}
