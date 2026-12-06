mod config;
mod exec;
mod fetch;
mod parser;
mod prompt;

use parser::{ChainOp, CmdSpec};
use rustyline::completion::FilenameCompleter;
use rustyline::error::ReadlineError;
use rustyline::highlight::{Highlighter, MatchingBracketHighlighter};
use rustyline::hint::HistoryHinter;
use rustyline::history::DefaultHistory;
use rustyline::{Completer, CompletionType, Config, Editor, Helper, Hinter};
use std::borrow::Cow;
use std::collections::HashMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

#[derive(Helper, Completer, Hinter)]
struct PshHelper {
    #[rustyline(Completer)]
    completer: FilenameCompleter,
    #[rustyline(Hinter)]
    hinter: HistoryHinter,
    highlighter: MatchingBracketHighlighter,
    colored_prompt: String,
}

impl rustyline::validate::Validator for PshHelper {}

impl Highlighter for PshHelper {
    fn highlight<'l>(&self, line: &'l str, pos: usize) -> Cow<'l, str> {
        self.highlighter.highlight(line, pos)
    }

    fn highlight_prompt<'b, 's: 'b, 'p: 'b>(
        &'s self,
        prompt: &'p str,
        default: bool,
    ) -> Cow<'b, str> {
        if default && !self.colored_prompt.is_empty() {
            Cow::Borrowed(&self.colored_prompt)
        } else {
            Cow::Borrowed(prompt)
        }
    }

    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        Cow::Owned(format!("\x1b[90m{}\x1b[0m", hint))
    }

    fn highlight_candidate<'c>(
        &self,
        candidate: &'c str,
        completion: rustyline::CompletionType,
    ) -> Cow<'c, str> {
        self.highlighter.highlight_candidate(candidate, completion)
    }

    fn highlight_char(&self, line: &str, pos: usize, forced: bool) -> bool {
        self.highlighter.highlight_char(line, pos, forced)
    }
}

struct ShellState {
    aliases: HashMap<String, String>,
    prev_dir: Option<PathBuf>,
    last_status: i32,
    history_lines: Vec<String>,
}

fn main() {
    let mut state = ShellState {
        aliases: HashMap::new(),
        prev_dir: env::current_dir().ok(),
        last_status: 0,
        history_lines: Vec::new(),
    };

    if let Some(rc) = config::ensure_rc_file() {
        let _ = source_file(&rc, &mut state);
    }

    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(first) = args.first() {
        if first == "-c" {
            let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("");
            let _ = eval_line(cmd, &mut state);
            std::process::exit(state.last_status);
        }
        if !first.starts_with('-') {
            let path = Path::new(first);
            let _ = source_file(path, &mut state);
            std::process::exit(state.last_status);
        }
    }

    // Non-interactive stdin (e.g. piped script)
    if !io::stdin().is_terminal() {
        let mut buf = String::new();
        if io::Read::read_to_string(&mut io::stdin(), &mut buf).is_ok() {
            for line in buf.lines() {
                if eval_line(line, &mut state) {
                    break;
                }
            }
        }
        std::process::exit(state.last_status);
    }

    println!(
        "\x1b[35mpsh\x1b[0m (Pulse Shell) v{} — PulseOS Edition. Type 'help' for built-ins, 'exit' to quit.\n",
        env!("CARGO_PKG_VERSION")
    );

    let rl_config = Config::builder()
        .max_history_size(10_000)
        .expect("valid history size")
        .history_ignore_dups(true)
        .expect("valid ignore_dups")
        .history_ignore_space(true)
        .completion_type(CompletionType::List)
        .build();

    let helper = PshHelper {
        completer: FilenameCompleter::new(),
        hinter: HistoryHinter::new(),
        highlighter: MatchingBracketHighlighter::new(),
        colored_prompt: String::new(),
    };
    let mut rl: Editor<PshHelper, DefaultHistory> =
        Editor::with_config(rl_config).expect("Failed to initialize line editor");
    rl.set_helper(Some(helper));

    if let Some(hist) = config::history_path() {
        let _ = rl.load_history(&hist);
    }

    loop {
        let parts = prompt::build_prompt_parts(state.last_status);
        let plain_prompt = parts.plain();
        if let Some(h) = rl.helper_mut() {
            h.colored_prompt = parts.colored();
        }

        match rl.readline(&plain_prompt) {
            Ok(line) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let _ = rl.add_history_entry(trimmed);
                state.history_lines.push(trimmed.to_string());

                if eval_line(&line, &mut state) {
                    break;
                }
            }
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => break,
            Err(err) => {
                eprintln!("\x1b[31mpsh error:\x1b[0m {:?}", err);
                break;
            }
        }
    }

    if let Some(hist) = config::history_path() {
        let _ = rl.save_history(&hist);
    }
    std::process::exit(state.last_status);
}

fn source_file(path: &Path, state: &mut ShellState) -> bool {
    let Ok(content) = fs::read_to_string(path) else {
        eprintln!("\x1b[31msource:\x1b[0m cannot read {}", path.display());
        state.last_status = 1;
        return false;
    };
    for line in content.lines() {
        if eval_line(line, state) {
            return true;
        }
    }
    false
}

/// Evaluates a single line. Returns `true` if the shell should exit.
fn eval_line(line: &str, state: &mut ShellState) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return false;
    }

    let raw_chains = match parser::split_chains(trimmed) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("\x1b[31mpsh syntax error:\x1b[0m {}", e);
            state.last_status = 2;
            return false;
        }
    };

    for (op, raw_pipeline) in raw_chains {
        let should_run = match op {
            ChainOp::Start | ChainOp::Seq => true,
            ChainOp::And => state.last_status == 0,
            ChainOp::Or => state.last_status != 0,
        };
        if !should_run {
            continue;
        }

        let expanded = config::expand_alias(&raw_pipeline, &state.aliases);
        let pipeline = match parser::parse_pipeline(&expanded, state.last_status) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("\x1b[31mpsh syntax error:\x1b[0m {}", e);
                state.last_status = 2;
                return false;
            }
        };

        if pipeline.len() == 1 {
            if let Some((code, exit_now)) = try_builtin(&pipeline[0], state) {
                state.last_status = code;
                if exit_now {
                    return true;
                }
                continue;
            }
        }

        state.last_status = exec::run_pipeline(&pipeline);
    }
    false
}

fn builtin_writer(spec: &CmdSpec) -> io::Result<Box<dyn Write>> {
    if let Some((ref path, append)) = spec.stdout_file {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)?;
        Ok(Box::new(file))
    } else {
        Ok(Box::new(io::stdout()))
    }
}

/// Returns `Some((exit_code, should_exit_shell))` if `spec` is a built-in command.
fn try_builtin(spec: &CmdSpec, state: &mut ShellState) -> Option<(i32, bool)> {
    match spec.program.as_str() {
        "exit" | "quit" => {
            let code = spec
                .args
                .first()
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(state.last_status);
            Some((code, true))
        }
        "true" => Some((0, false)),
        "false" => Some((1, false)),
        "pwd" => {
            let Ok(mut out) = builtin_writer(spec) else {
                return Some((1, false));
            };
            if let Ok(dir) = env::current_dir() {
                let _ = writeln!(out, "{}", dir.display());
            }
            Some((0, false))
        }
        "echo" => {
            let mut out = match builtin_writer(spec) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("\x1b[31mpsh:\x1b[0m {}", e);
                    return Some((1, false));
                }
            };
            let (no_newline, rest) = if spec.args.first().map(|s| s.as_str()) == Some("-n") {
                (true, &spec.args[1..])
            } else {
                (false, spec.args.as_slice())
            };
            let text = rest.join(" ");
            if no_newline {
                let _ = write!(out, "{}", text);
                let _ = out.flush();
            } else {
                let _ = writeln!(out, "{}", text);
            }
            Some((0, false))
        }
        "clear" | "cls" => {
            print!("\x1b[2J\x1b[3J\x1b[1;1H");
            let _ = io::stdout().flush();
            Some((0, false))
        }
        "help" => {
            if let Ok(mut out) = builtin_writer(spec) {
                let _ = print_help(&mut out);
            }
            Some((0, false))
        }
        "pulsefetch" => {
            let mut out = match builtin_writer(spec) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("\x1b[31mpsh:\x1b[0m {}", e);
                    return Some((1, false));
                }
            };
            if let Err(e) = fetch::run_pulsefetch(&mut out) {
                eprintln!("\x1b[31mpulsefetch:\x1b[0m {}", e);
                return Some((1, false));
            }
            Some((0, false))
        }
        "cd" => {
            let code = handle_cd(&spec.args, &mut state.prev_dir);
            Some((code, false))
        }
        "source" | "." => {
            let Some(file) = spec.args.first() else {
                eprintln!("Usage: source <file>");
                return Some((1, false));
            };
            let _ = source_file(Path::new(file), state);
            Some((state.last_status, false))
        }
        "env" => {
            let Ok(mut out) = builtin_writer(spec) else {
                return Some((1, false));
            };
            for (k, v) in env::vars() {
                let _ = writeln!(out, "{}={}", k, v);
            }
            Some((0, false))
        }
        "history" => {
            let Ok(mut out) = builtin_writer(spec) else {
                return Some((1, false));
            };
            for (i, line) in state.history_lines.iter().enumerate() {
                let _ = writeln!(out, "{:>4}  {}", i + 1, line);
            }
            Some((0, false))
        }
        "which" | "type" => {
            let Ok(mut out) = builtin_writer(spec) else {
                return Some((1, false));
            };
            let mut all_found = true;
            let builtins = [
                "cd", "pwd", "echo", "export", "unset", "alias", "unalias", "source", ".",
                "which", "type", "env", "history", "pulsefetch", "clear", "cls", "help", "exit",
                "quit", "true", "false",
            ];
            for name in &spec.args {
                if let Some(val) = state.aliases.get(name) {
                    let _ = writeln!(out, "{}: aliased to {}", name, val);
                } else if builtins.contains(&name.as_str()) {
                    let _ = writeln!(out, "{}: psh built-in", name);
                } else if let Some(path) = exec::find_in_path(name) {
                    let _ = writeln!(out, "{}", path.display());
                } else {
                    eprintln!("{} not found", name);
                    all_found = false;
                }
            }
            Some((if all_found { 0 } else { 1 }, false))
        }
        "export" => {
            if spec.args.is_empty() {
                if let Ok(mut out) = builtin_writer(spec) {
                    for (k, v) in env::vars() {
                        let _ = writeln!(out, "export {}={}", k, v);
                    }
                }
                return Some((0, false));
            }
            for arg in &spec.args {
                if let Some((k, v)) = arg.split_once('=') {
                    if k.is_empty() || k.contains('\0') || v.contains('\0') {
                        eprintln!("\x1b[31mexport:\x1b[0m invalid variable '{}'", k);
                        return Some((1, false));
                    }
                    // SAFETY: psh is single-threaded during built-in execution.
                    unsafe { env::set_var(k, v) };
                } else {
                    eprintln!("Usage: export KEY=VALUE");
                    return Some((1, false));
                }
            }
            Some((0, false))
        }
        "unset" => {
            for arg in &spec.args {
                if arg.is_empty() || arg.contains('=') || arg.contains('\0') {
                    eprintln!("\x1b[31munset:\x1b[0m invalid variable '{}'", arg);
                    return Some((1, false));
                }
                // SAFETY: psh is single-threaded during built-in execution.
                unsafe { env::remove_var(arg) };
            }
            Some((0, false))
        }
        "alias" => {
            if spec.args.is_empty() {
                if let Ok(mut out) = builtin_writer(spec) {
                    for (k, v) in state.aliases.iter() {
                        let _ = writeln!(out, "alias {}='{}'", k, v);
                    }
                }
                return Some((0, false));
            }
            let joined = format!("alias {}", spec.args.join(" "));
            if let Some((k, v)) = config::parse_alias_line(&joined) {
                state.aliases.insert(k, v);
                Some((0, false))
            } else {
                eprintln!("Usage: alias name=value");
                Some((1, false))
            }
        }
        "unalias" => {
            if let Some(name) = spec.args.first() {
                state.aliases.remove(name);
                Some((0, false))
            } else {
                eprintln!("Usage: unalias <name>");
                Some((1, false))
            }
        }
        _ => None,
    }
}

fn handle_cd(args: &[String], prev_dir: &mut Option<PathBuf>) -> i32 {
    let current = env::current_dir().ok();
    let target = match args.first().map(|s| s.as_str()) {
        None | Some("~") => dirs::home_dir(),
        Some("-") => {
            if prev_dir.is_none() {
                eprintln!("\x1b[31mcd:\x1b[0m OLDPWD not set");
                return 1;
            }
            prev_dir.clone()
        }
        Some(p) => {
            if let Some(sub) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
                dirs::home_dir().map(|h| h.join(sub))
            } else {
                Some(Path::new(p).to_path_buf())
            }
        }
    };

    if let Some(path) = target {
        if let Err(e) = env::set_current_dir(&path) {
            eprintln!("\x1b[31mcd:\x1b[0m {}", e);
            return 1;
        }
        *prev_dir = current;
        0
    } else {
        1
    }
}

fn print_help(out: &mut dyn Write) -> io::Result<()> {
    writeln!(
        out,
        "Pulse Shell (psh) v{} built-in commands:",
        env!("CARGO_PKG_VERSION")
    )?;
    writeln!(out, "  cd <dir | ~ | ->    Change directory")?;
    writeln!(out, "  pwd                 Print working directory")?;
    writeln!(out, "  echo [-n] ...       Print text")?;
    writeln!(out, "  export [KEY=VAL]    List or set environment variables")?;
    writeln!(out, "  unset KEY           Remove environment variable")?;
    writeln!(out, "  alias [k=v]         List or set aliases (~/.pshrc)")?;
    writeln!(out, "  unalias <k>         Remove an alias")?;
    writeln!(out, "  source <file>       Execute commands from a file")?;
    writeln!(out, "  which / type <cmd>  Show how a command resolves")?;
    writeln!(out, "  env / history       Print env vars or session history")?;
    writeln!(out, "  pulsefetch          Show system info")?;
    writeln!(out, "  clear / cls         Clear the screen")?;
    writeln!(out, "  exit [code]         Exit psh")?;
    writeln!(out, "  |, &&, ||, ;        Pipes and command chaining")?;
    writeln!(out, "  >, >>, <, 2>, 2>&1  I/O redirection")
}
