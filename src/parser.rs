use std::env;

#[derive(Debug, Clone, PartialEq)]
pub enum ChainOp {
    Start,
    And, // &&
    Or,  // ||
    Seq, // ;
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdSpec {
    pub program: String,
    pub args: Vec<String>,
    pub stdin_file: Option<String>,
    pub stdout_file: Option<(String, bool)>, // (path, append)
    pub stderr_file: Option<(String, bool)>, // (path, append)
    pub stderr_to_stdout: bool,              // 2>&1
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChainItem {
    pub op: ChainOp,
    pub pipeline: Vec<CmdSpec>,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String, bool), // (value, was_quoted)
    Pipe,
    And,
    Or,
    Semi,
    RedirectIn,
    RedirectOut,
    RedirectAppend,
    RedirectErr,
    RedirectErrAppend,
    RedirectErrToOut, // 2>&1
}

/// Tokenizes a command line respecting `'...'`, `"..."`, `\`, and `$VAR` / `$?` expansion.
fn tokenize(input: &str, last_status: i32) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_word = false;
    let mut was_quoted = false;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    let flush = |tokens: &mut Vec<Token>, current: &mut String, has_word: &mut bool, was_quoted: &mut bool| {
        if *has_word || !current.is_empty() {
            tokens.push(Token::Word(std::mem::take(current), *was_quoted));
            *has_word = false;
            *was_quoted = false;
        }
    };

    while i < chars.len() {
        let c = chars[i];

        if c.is_whitespace() {
            flush(&mut tokens, &mut current, &mut has_word, &mut was_quoted);
            i += 1;
            continue;
        }

        if c == '#' && !has_word && current.is_empty() {
            // Comment: ignore rest of line
            break;
        }

        match c {
            '\'' => {
                // Single-quoted string: literal, no escaping or variable expansion
                has_word = true;
                was_quoted = true;
                i += 1;
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    current.push(chars[i]);
                    i += 1;
                }
                if !closed {
                    return Err("unterminated single quote".to_string());
                }
            }
            '"' => {
                // Double-quoted string: supports \" \\ and $VAR expansion
                has_word = true;
                was_quoted = true;
                i += 1;
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '"' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        let next = chars[i + 1];
                        if next == '"' || next == '\\' || next == '$' {
                            current.push(next);
                            i += 2;
                            continue;
                        }
                    }
                    if chars[i] == '$' {
                        let (val, next_i) = read_env_var(&chars, i + 1, last_status)?;
                        current.push_str(&val);
                        i = next_i;
                        continue;
                    }
                    current.push(chars[i]);
                    i += 1;
                }
                if !closed {
                    return Err("unterminated double quote".to_string());
                }
            }
            '\\' => {
                has_word = true;
                #[cfg(target_os = "windows")]
                {
                    current.push('\\');
                    i += 1;
                }
                #[cfg(not(target_os = "windows"))]
                {
                    if i + 1 < chars.len() {
                        current.push(chars[i + 1]);
                        i += 2;
                    } else {
                        return Err("trailing backslash".to_string());
                    }
                }
            }
            '$' => {
                has_word = true;
                let (val, next_i) = read_env_var(&chars, i + 1, last_status)?;
                current.push_str(&val);
                i = next_i;
            }
            '|' => {
                flush(&mut tokens, &mut current, &mut has_word, &mut was_quoted);
                if i + 1 < chars.len() && chars[i + 1] == '|' {
                    tokens.push(Token::Or);
                    i += 2;
                } else {
                    tokens.push(Token::Pipe);
                    i += 1;
                }
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                flush(&mut tokens, &mut current, &mut has_word, &mut was_quoted);
                tokens.push(Token::And);
                i += 2;
            }
            ';' => {
                flush(&mut tokens, &mut current, &mut has_word, &mut was_quoted);
                tokens.push(Token::Semi);
                i += 1;
            }
            '>' => {
                flush(&mut tokens, &mut current, &mut has_word, &mut was_quoted);
                if i + 1 < chars.len() && chars[i + 1] == '>' {
                    tokens.push(Token::RedirectAppend);
                    i += 2;
                } else {
                    tokens.push(Token::RedirectOut);
                    i += 1;
                }
            }
            '<' => {
                flush(&mut tokens, &mut current, &mut has_word, &mut was_quoted);
                tokens.push(Token::RedirectIn);
                i += 1;
            }
            '2' if !has_word && current.is_empty() && i + 1 < chars.len() && chars[i + 1] == '>' => {
                if i + 3 < chars.len() && chars[i + 2] == '&' && chars[i + 3] == '1' {
                    tokens.push(Token::RedirectErrToOut);
                    i += 4;
                } else if i + 2 < chars.len() && chars[i + 2] == '>' {
                    tokens.push(Token::RedirectErrAppend);
                    i += 3;
                } else {
                    tokens.push(Token::RedirectErr);
                    i += 2;
                }
            }
            _ => {
                has_word = true;
                current.push(c);
                i += 1;
            }
        }
    }

    flush(&mut tokens, &mut current, &mut has_word, &mut was_quoted);
    Ok(tokens)
}

fn read_env_var(chars: &[char], start: usize, last_status: i32) -> Result<(String, usize), String> {
    if start >= chars.len() {
        return Ok(("$".to_string(), start));
    }
    if chars[start] == '?' {
        return Ok((last_status.to_string(), start + 1));
    }
    if chars[start] == '{' {
        let mut i = start + 1;
        let mut name = String::new();
        while i < chars.len() && chars[i] != '}' {
            name.push(chars[i]);
            i += 1;
        }
        if i >= chars.len() || chars[i] != '}' {
            return Err("unterminated ${...} variable expansion".to_string());
        }
        i += 1;
        let val = if name == "?" {
            last_status.to_string()
        } else {
            env::var(&name).unwrap_or_default()
        };
        return Ok((val, i));
    }

    let mut i = start;
    let mut name = String::new();
    while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
        name.push(chars[i]);
        i += 1;
    }
    if name.is_empty() {
        Ok(("$".to_string(), start))
    } else {
        Ok((env::var(&name).unwrap_or_default(), i))
    }
}

/// Splits a full command line on unquoted `&&`, `||`, `;` (and strips `#` comments)
/// so each stage can expand aliases and `$VAR`/`$?` right before it executes.
pub fn split_chains(input: &str) -> Result<Vec<(ChainOp, String)>, String> {
    let mut chains = Vec::new();
    let mut buf = String::new();
    let mut current_op = ChainOp::Start;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;

    while i < chars.len() {
        let c = chars[i];

        if in_single {
            if c == '\'' {
                in_single = false;
            }
            buf.push(c);
            i += 1;
            continue;
        }

        if in_double {
            if c == '\\' && i + 1 < chars.len() {
                buf.push(c);
                buf.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_double = false;
            }
            buf.push(c);
            i += 1;
            continue;
        }

        match c {
            '\'' => {
                in_single = true;
                buf.push(c);
                i += 1;
            }
            '"' => {
                in_double = true;
                buf.push(c);
                i += 1;
            }
            '#' if buf.trim().is_empty() || buf.ends_with(char::is_whitespace) => {
                break;
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                let trimmed = buf.trim().to_string();
                if trimmed.is_empty() {
                    return Err("unexpected `&&`".to_string());
                }
                chains.push((current_op, trimmed));
                buf.clear();
                current_op = ChainOp::And;
                i += 2;
                if chars[i..].iter().all(|ch| ch.is_whitespace()) {
                    return Err("unexpected trailing `&&`".to_string());
                }
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                let trimmed = buf.trim().to_string();
                if trimmed.is_empty() {
                    return Err("unexpected `||`".to_string());
                }
                chains.push((current_op, trimmed));
                buf.clear();
                current_op = ChainOp::Or;
                i += 2;
                if chars[i..].iter().all(|ch| ch.is_whitespace()) {
                    return Err("unexpected trailing `||`".to_string());
                }
            }
            ';' => {
                let trimmed = buf.trim().to_string();
                if !trimmed.is_empty() {
                    chains.push((current_op, trimmed));
                    buf.clear();
                }
                current_op = ChainOp::Seq;
                i += 1;
            }
            _ => {
                buf.push(c);
                i += 1;
            }
        }
    }

    if in_single {
        return Err("unterminated single quote".to_string());
    }
    if in_double {
        return Err("unterminated double quote".to_string());
    }

    let trimmed = buf.trim().to_string();
    if !trimmed.is_empty() {
        chains.push((current_op, trimmed));
    }

    Ok(chains)
}

/// Parses a single pipeline (already split by `split_chains`) into `CmdSpec` stages.
pub fn parse_pipeline(input: &str, last_status: i32) -> Result<Vec<CmdSpec>, String> {
    let chains = parse_line(input, last_status)?;
    Ok(chains.into_iter().flat_map(|c| c.pipeline).collect())
}

/// Parses a full command line into chained pipelines (`&&`, `||`, `;`, `|`, redirections).
pub fn parse_line(input: &str, last_status: i32) -> Result<Vec<ChainItem>, String> {
    let tokens = tokenize(input, last_status)?;
    if tokens.is_empty() {
        return Ok(Vec::new());
    }

    let mut chains = Vec::new();
    let mut current_op = ChainOp::Start;
    let mut current_pipeline = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut stdin_file = None;
    let mut stdout_file = None;
    let mut stderr_file = None;
    let mut stderr_to_stdout = false;

    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            Token::Word(w, quoted) => {
                let expanded_word = if !quoted { expand_tilde(w) } else { w.clone() };
                if !quoted
                    && (expanded_word.contains('*') || expanded_word.contains('?'))
                    && !words.is_empty()
                {
                    if let Ok(paths) = glob::glob(&expanded_word) {
                        let mut matches: Vec<String> = paths
                            .filter_map(|p| p.ok())
                            .map(|p| p.display().to_string())
                            .collect();
                        if !matches.is_empty() {
                            words.append(&mut matches);
                            i += 1;
                            continue;
                        }
                    }
                }
                words.push(expanded_word);
                i += 1;
            }
            Token::RedirectErrToOut => {
                stderr_to_stdout = true;
                i += 1;
            }
            Token::RedirectIn | Token::RedirectOut | Token::RedirectAppend | Token::RedirectErr | Token::RedirectErrAppend => {
                let op = tokens[i].clone();
                i += 1;
                let Some(Token::Word(path, quoted)) = tokens.get(i) else {
                    return Err("expected file path after redirection".to_string());
                };
                let path = if !quoted { expand_tilde(path) } else { path.clone() };
                match op {
                    Token::RedirectIn => stdin_file = Some(path),
                    Token::RedirectOut => stdout_file = Some((path, false)),
                    Token::RedirectAppend => stdout_file = Some((path, true)),
                    Token::RedirectErr => stderr_file = Some((path, false)),
                    Token::RedirectErrAppend => stderr_file = Some((path, true)),
                    _ => {}
                }
                i += 1;
            }
            Token::Pipe => {
                if words.is_empty() {
                    return Err("unexpected `|`".to_string());
                }
                let program = words.remove(0);
                current_pipeline.push(CmdSpec {
                    program,
                    args: std::mem::take(&mut words),
                    stdin_file: stdin_file.take(),
                    stdout_file: stdout_file.take(),
                    stderr_file: stderr_file.take(),
                    stderr_to_stdout: std::mem::take(&mut stderr_to_stdout),
                });
                i += 1;
            }
            Token::And | Token::Or | Token::Semi => {
                if words.is_empty() {
                    return Err("unexpected operator".to_string());
                }
                let program = words.remove(0);
                current_pipeline.push(CmdSpec {
                    program,
                    args: std::mem::take(&mut words),
                    stdin_file: stdin_file.take(),
                    stdout_file: stdout_file.take(),
                    stderr_file: stderr_file.take(),
                    stderr_to_stdout: std::mem::take(&mut stderr_to_stdout),
                });
                chains.push(ChainItem {
                    op: current_op,
                    pipeline: std::mem::take(&mut current_pipeline),
                });
                current_op = match tokens[i] {
                    Token::And => ChainOp::And,
                    Token::Or => ChainOp::Or,
                    Token::Semi => ChainOp::Seq,
                    _ => ChainOp::Start,
                };
                if i + 1 >= tokens.len() && !matches!(tokens[i], Token::Semi) {
                    return Err("unexpected trailing operator".to_string());
                }
                i += 1;
            }
        }
    }

    if !words.is_empty() {
        let program = words.remove(0);
        current_pipeline.push(CmdSpec {
            program,
            args: words,
            stdin_file,
            stdout_file,
            stderr_file,
            stderr_to_stdout,
        });
    } else if !current_pipeline.is_empty() {
        return Err("unexpected trailing `|`".to_string());
    } else if stdin_file.is_some() || stdout_file.is_some() || stderr_file.is_some() || stderr_to_stdout {
        return Err("redirection without a command".to_string());
    }
    if !current_pipeline.is_empty() {
        chains.push(ChainItem {
            op: current_op,
            pipeline: current_pipeline,
        });
    }

    Ok(chains)
}

fn expand_tilde(word: &str) -> String {
    if word == "~" {
        return dirs::home_dir()
            .map(|h| h.display().to_string())
            .unwrap_or_else(|| word.to_string());
    }
    if let Some(sub) = word.strip_prefix("~/").or_else(|| word.strip_prefix("~\\")) {
        if let Some(home) = dirs::home_dir() {
            return home.join(sub).display().to_string();
        }
    }
    word.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_git_commit_quotes() {
        let parsed = parse_line(r#"git commit -m "feat: hello world""#, 0).unwrap();
        assert_eq!(parsed.len(), 1);
        let cmd = &parsed[0].pipeline[0];
        assert_eq!(cmd.program, "git");
        assert_eq!(cmd.args, vec!["commit", "-m", "feat: hello world"]);
    }

    #[test]
    fn test_chain_and_redirection() {
        let parsed = parse_line("cargo build && echo ok > out.txt", 0).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].op, ChainOp::Start);
        assert_eq!(parsed[1].op, ChainOp::And);
        assert_eq!(
            parsed[1].pipeline[0].stdout_file,
            Some(("out.txt".to_string(), false))
        );
    }

    #[test]
    fn test_last_status_expansion() {
        let parsed = parse_line("echo $?", 42).unwrap();
        assert_eq!(parsed[0].pipeline[0].args, vec!["42"]);
    }

    #[test]
    fn test_comments_and_stderr_to_out() {
        let parsed = parse_line("cargo build 2>&1 # build log", 0).unwrap();
        assert_eq!(parsed[0].pipeline[0].args, vec!["build"]);
        assert!(parsed[0].pipeline[0].stderr_to_stdout);
    }
}
