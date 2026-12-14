use std::io::Read;
use std::process::{Command, ExitCode};

const USAGE: &str = "\
typebash: compile TypeScript to bash

Usage:
  typebash build <file.ts> [-o <out.sh>]   write bash to <out.sh> or stdout
  typebash run <file.ts> [args...]         compile and run with bash
  typebash check <file.ts>...              compile only, report every error
  typebash types                           print typebash.d.ts for editors and tsc

Use - as <file.ts> to read from stdin.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    match args.first().map(String::as_str) {
        Some("build") => {
            let (input, out) = match &args[1..] {
                [input] => (input, None),
                [input, flag, out] if flag == "-o" => (input, Some(out)),
                _ => return Err(USAGE.into()),
            };
            let script = build(input)?;
            match out {
                None => print!("{script}"),
                Some(path) => write_executable(path, &script)?,
            }
            Ok(ExitCode::SUCCESS)
        }
        Some("run") if args.len() >= 2 => {
            let script = build(&args[1])?;
            let status = Command::new("bash")
                .arg("-c")
                .arg(&script)
                .arg(&args[1])
                .args(&args[2..])
                .status()
                .map_err(|e| format!("typebash: cannot run bash: {e}"))?;
            Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
        }
        Some("check") if args.len() >= 2 => {
            let mut failed = false;
            for path in &args[1..] {
                if let Err(msg) = build(path) {
                    eprintln!("{msg}");
                    failed = true;
                }
            }
            Ok(if failed {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            })
        }
        Some("types") if args.len() == 1 => {
            print!("{}", include_str!("../typebash.d.ts"));
            Ok(ExitCode::SUCCESS)
        }
        Some("-h" | "--help") => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some("-V" | "--version") => {
            println!("typebash {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}

fn build(path: &str) -> Result<String, String> {
    if path != "-" {
        return typebash::compile_file(path.as_ref()).map_err(|e| e.to_string());
    }
    let mut source = String::new();
    std::io::stdin()
        .read_to_string(&mut source)
        .map_err(|e| format!("typebash: stdin: {e}"))?;
    let dir = std::env::current_dir().map_err(|e| format!("typebash: {e}"))?;
    typebash::compile_stdin(source, &dir).map_err(|e| e.to_string())
}

fn write_executable(path: &str, script: &str) -> Result<(), String> {
    std::fs::write(path, script).map_err(|e| format!("typebash: {path}: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("typebash: {path}: {e}"))?;
    }
    Ok(())
}
