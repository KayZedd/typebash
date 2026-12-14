//! Golden tests.
//!
//! `tests/cases/NAME.ts` is compiled, run with bash and compared with
//! `NAME.out`. A first line `// exit: N` sets the expected exit status.
//! Set `TYPEBASH_BLESS=1` to rewrite the `.out` files from the current output.
//!
//! Files in subfolders are only imported by the cases.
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
        let script = match typebash::compile_file(&path) {
            Ok(s) => s,
            Err(e) => {
                failures.push(e.to_string());
                continue;
            }
        };
        let script_path = tmp.join(format!("{name}.sh"));
        fs::write(&script_path, &script).unwrap();
        let output = Command::new("bash")
            .arg(&script_path)
            .args(["one", "two words"])
            .env("TB_TEST", "hi")
            .env("LC_ALL", "C.UTF-8")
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
        match typebash::compile_file(&path) {
            Ok(_) => failures.push(format!("{}: compiled, want error `{want}`", path.display())),
            Err(typebash::FileError::Compile {
                path: at,
                source: text,
                error,
            }) => {
                let (line, _) = error.line_col(&text);
                if !error.message.contains(want) {
                    failures.push(format!(
                        "{}\nwant `{want}`",
                        error.render(&at.display().to_string(), &text)
                    ));
                } else if at == path && line < 2 {
                    // Errors point into the code, never at the header comment.
                    failures.push(format!("{}: error reported on line {line}", path.display()));
                }
            }
            Err(e) => failures.push(e.to_string()),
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

/// Strings built from shell metacharacters survive every place a
/// template can put them. The generator is seeded, so failures reproduce.
#[test]
fn interpolation_round_trips() {
    const CHARS: &[&str] = &[
        "$", "`", "'", "\"", "\\", "*", "?", "[", "]", "{", "}", "(", ")", ";", "&", "|", "<", ">",
        "~", "#", "!", " ", "\t", "\n", "\u{1}", "%", "=", ",", "-", "a", "é", "😀", "$(", "${",
        "\\n", "-n", "--",
    ];
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut items = vec![String::new()];
    for _ in 0..80 {
        let len = next() % 12;
        let s: String = (0..=len)
            .map(|_| CHARS[(next() % CHARS.len() as u64) as usize])
            .collect();
        items.push(s);
    }
    let literal = |s: &str| {
        let mut out = String::from("\"");
        for c in s.chars() {
            if c.is_ascii_alphanumeric() || c == ' ' {
                out.push(c);
            } else {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
        }
        out + "\""
    };
    let list: Vec<String> = items.iter().map(|s| literal(s)).collect();
    let source = format!(
        r#"import {{ $ }} from "typebash";
const xs: string[] = [{}];
let bad = 0;
for (const x of xs) {{
  const want = [x + ".", "pre " + x + " post.", "q" + x + "q.", "./" + x + "/z.", x + "|.", x + "|."];
  const got = [
    $`printf '%s.' ${{x}}`,
    $`printf '%s.' "pre ${{x}} post"`,
    $`printf '%s.' 'q${{x}}q'`,
    $`printf '%s.' ./${{x}}/z`,
    $`printf '%s.' "$(printf '%s|' ${{x}})"`,
    $`printf '%s.' "$(printf '%s|' "${{x}}")"`,
  ];
  for (let i = 0; i < want.length; i++) {{
    if (got[i] !== want[i]) {{
      bad++;
      console.log(`context ${{i}}: [${{x}}] gave [${{got[i]}}]`);
    }}
  }}
}}
console.log(`bad ${{bad}}`);
"#,
        list.join(", ")
    );
    let script =
        typebash::compile(&source).unwrap_or_else(|e| panic!("{}", e.render("fuzz.ts", &source)));
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fuzz.sh");
    fs::write(&path, &script).unwrap();
    let out = Command::new("bash").arg(&path).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.ends_with("bad 0\n"),
        "{stdout}{}--- script {}",
        String::from_utf8_lossy(&out.stderr),
        path.display()
    );
}

#[test]
fn errors_in_imported_files_name_that_file() {
    let out = cli(&["build", "tests/errors/import_cycle.ts"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with("tests/errors/lib/cycle_b.ts:1:19: error: circular import: tests/errors/lib/cycle_a.ts imports this file back"),
        "{stderr}"
    );
}

#[test]
fn stdin_imports_resolve_from_the_current_folder() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_typebash"))
        .args(["run", "-"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            b"import { twice } from \"./tests/cases/lib/math.ts\";\nconsole.log(twice(2));\n",
        )
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "math loads\n4\n");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
