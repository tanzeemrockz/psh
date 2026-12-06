mod config;
mod exec;
mod prompt;

use rustyline::error::ReadlineError;
use rustyline::DefaultEditor;
use std::env;
use std::path::Path;

fn main() {
    println!("\x1b[35mpsh\x1b[0m (Pulse Shell) v0.1 — PulseOS Edition. Type 'help' for built-ins, 'exit' to quit.\n");

    let mut rl = DefaultEditor::new().expect("Failed to initialize line editor");
    if let Some(hist) = config::history_path() {
        let _ = rl.load_history(&hist);
    }

    let mut aliases = config::load_aliases();
    let mut prev_dir = env::current_dir().ok();

    loop {
        let prompt_str = prompt::build_prompt();
        match rl.readline(&prompt_str) {
            Ok(line) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }

                let _ = rl.add_history_entry(trimmed);
                let expanded = config::expand_alias(trimmed, &aliases);

                // Handle built-ins only when not piped
                if !expanded.contains('|') {
                    let mut parts = expanded.split_whitespace();
                    let cmd = parts.next().unwrap_or("");
                    let args: Vec<&str> = parts.collect();

                    match cmd {
                        "exit" | "quit" => break,
                        "pwd" => {
                            if let Ok(dir) = env::current_dir() {
                                println!("{}", dir.display());
                            }
                        }
                        "clear" | "cls" => print!("\x1b[2J\x1b[1;1H"),
                        "help" => print_help(),
                        "cd" => handle_cd(&args, &mut prev_dir),
                        "alias" => {
                            if args.is_empty() {
                                for (k, v) in &aliases {
                                    println!("alias {}='{}'", k, v);
                                }
                            } else if let Some((k, v)) = config::parse_alias_line(&expanded) {
                                aliases.insert(k, v);
                            } else {
                                eprintln!("Usage: alias name=value");
                            }
                        }
                        "unalias" => {
                            if let Some(name) = args.first() {
                                aliases.remove(*name);
                            } else {
                                eprintln!("Usage: unalias <name>");
                            }
                        }
                        _ => exec::run_pipeline(&expanded),
                    }
                } else {
                    exec::run_pipeline(&expanded);
                }
            }
            Err(ReadlineError::Interrupted) => {
                // Ctrl+C: just print a new line and continue
                continue;
            }
            Err(ReadlineError::Eof) => {
                // Ctrl+D: exit cleanly
                break;
            }
            Err(err) => {
                eprintln!("\x1b[31mpsh error:\x1b[0m {:?}", err);
                break;
            }
        }
    }

    if let Some(hist) = config::history_path() {
        let _ = rl.save_history(&hist);
    }
}

fn handle_cd(args: &[&str], prev_dir: &mut Option<std::path::PathBuf>) {
    let current = env::current_dir().ok();
    let target = match args.first().copied() {
        None | Some("~") => dirs::home_dir(),
        Some("-") => prev_dir.clone(),
        Some(p) => Some(Path::new(p).to_path_buf()),
    };

    if let Some(path) = target {
        if let Err(e) = env::set_current_dir(&path) {
            eprintln!("\x1b[31mcd:\x1b[0m {}", e);
        } else {
            *prev_dir = current;
        }
    }
}

fn print_help() {
    println!("Pulse Shell (psh) built-in commands:");
    println!("  cd <dir | ~ | ->  Change directory");
    println!("  pwd               Print working directory");
    println!("  alias [k=v]       List or set aliases (also loaded from ~/.pshrc)");
    println!("  unalias <k>       Remove an alias");
    println!("  clear / cls       Clear the screen");
    println!("  exit / quit       Exit psh");
    println!("  cmd1 | cmd2       Pipe output between commands");
}
