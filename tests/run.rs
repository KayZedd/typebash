//! Golden tests.
//!
//! `tests/cases/NAME.ts` is compiled, run with bash and compared with
//! `NAME.out`. A first line `// exit: N` sets the expected exit status.
//! Set `TYPEBASH_BLESS=1` to rewrite the `.out` files from the current output.
//!
//! `tests/errors/NAME.ts` must fail to compile with a message containing the
//! text of its first line, `// error: TEXT`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn sources(dir: &str) -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "ts"))
        .collect();
    files.sort();
    files
}

fn header<'a>(source: &'a str, key: &str) -> Option<&'a str> {
    source
        .lines()
        .next()?
        .strip_prefix("// ")?
        .strip_prefix(key)?
        .strip_prefix(": ")
}

#[test]
fn cases() {
    let bless = std::env::var_os("TYPEBASH_BLESS").is_some();
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let mut failures = Vec::new();
    for path in sources("tests/cases") {
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let source = fs::read_to_string(&path).unwrap();
        let script = match typebash::compile(&source) {
            Ok(s) => s,
            Err(e) => {
                failures.push(e.render(&path.display().to_string(), &source));
                continue;
            }
        };
        let script_path = tmp.join(format!("{name}.sh"));
        fs::write(&script_path, &script).unwrap();
        let output = Command::new("bash")
            .arg(&script_path)
            .args(["one", "two words"])
            .env("TB_TEST", "hi")
            .env("REGISTRY", "ghcr.io/acme")
            .env_remove("TB_MISSING")
            .env_remove("TAG")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let want_code: i32 = header(&source, "exit").map_or(0, |c| c.parse().unwrap());
        let out_path = path.with_extension("out");
        if bless {
            fs::write(&out_path, stdout.as_bytes()).unwrap();
        }
        let want = fs::read_to_string(&out_path).unwrap_or_default();
        let code = output.status.code().unwrap_or(-1);
        if stdout != want || code != want_code {
            failures.push(format!(
                "{name}: exit {code} (want {want_code})\n--- stdout\n{stdout}--- want\n{want}--- stderr\n{}--- script {}",
                String::from_utf8_lossy(&output.stderr),
                script_path.display()
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn errors() {
    let mut failures = Vec::new();
    for path in sources("tests/errors") {
        let source = fs::read_to_string(&path).unwrap();
        let want = header(&source, "error").expect("first line must be `// error: ...`");
        match typebash::compile(&source) {
            Ok(_) => failures.push(format!("{}: compiled, want error `{want}`", path.display())),
            Err(e) if !e.message.contains(want) => failures
                .push(e.render(&path.display().to_string(), &source) + &format!("\nwant `{want}`")),
            Err(e) => {
                // Errors point into the code, never at the header comment.
                let (line, _) = e.line_col(&source);
                if line < 2 {
                    failures.push(format!("{}: error reported on line {line}", path.display()));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn render_points_at_the_error() {
    let source = "let a = 1;\nlet b = a / 2;\n";
    let err = typebash::compile(source).unwrap_err();
    assert_eq!(
        err.render("x.ts", source),
        "x.ts:2:9: error: `/` would be integer division in bash; write Math.trunc(a / b)\nlet b = a / 2;\n        ^"
    );
}

fn cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_typebash"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap()
}

#[test]
fn check_reports_every_failing_file() {
    let out = cli(&[
        "check",
        "tests/cases/basics.ts",
        "tests/errors/division.ts",
        "tests/errors/float.ts",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("tests/errors/division.ts:"), "{err}");
    assert!(err.contains("tests/errors/float.ts:"), "{err}");
    assert!(!err.contains("basics.ts"), "{err}");
    assert!(cli(&["check", "tests/cases/basics.ts"]).status.success());
}

#[test]
fn types_prints_the_declarations() {
    let out = cli(&["types"]);
    assert!(out.status.success());
    assert_eq!(
        out.stdout,
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("typebash.d.ts")).unwrap()
    );
}
