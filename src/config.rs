use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub fn rc_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".pshrc"))
}

pub fn history_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".psh_history"))
}

/// Loads aliases from `~/.pshrc` (creates a starter file if it doesn't exist).
pub fn load_aliases() -> HashMap<String, String> {
    let mut aliases = HashMap::new();
    let Some(path) = rc_path() else {
        return aliases;
    };

    if !path.exists() {
        let starter = "# Pulse Shell (psh) config\n# Example: alias gs=git status\n";
        let _ = fs::write(&path, starter);
        return aliases;
    }

    if let Ok(content) = fs::read_to_string(&path) {
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((name, val)) = parse_alias_line(line) {
                aliases.insert(name, val);
            }
        }
    }
    aliases
}

/// Parses `alias name=value` or `alias name='value'` / `alias name="value"`.
pub fn parse_alias_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("alias ")?.trim();
    let (name, val) = rest.split_once('=')?;
    let name = name.trim().to_string();
    let val = val.trim().trim_matches('\'').trim_matches('"').to_string();
    if name.is_empty() {
        return None;
    }
    Some((name, val))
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
    fn test_parse_alias_line() {
        assert_eq!(
            parse_alias_line("alias gs='git status'"),
            Some(("gs".to_string(), "git status".to_string()))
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
