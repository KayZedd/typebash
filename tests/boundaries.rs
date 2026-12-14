//! Diagnostic and CLI contracts, independent of the differential oracle.

use std::io::Write;
use std::process::{Command, Output, Stdio};

#[test]
fn unsupported_constructs_point_into_the_offending_line() {
    let cases = [
        ("function f(...a: number[]) {}", "rest parameters"),
        ("function f(a?: number) {}", "optional and default"),
        ("function f(a: number = 1) {}", "optional and default"),
        ("function f([x]: number[]) {}", "destructuring"),
        ("async function f() {}", "async and generator"),
        ("function* f() {}", "async and generator"),
        ("function f() {} function f() {}", "declared twice"),
        ("function f(): number { return; }", "must return number"),
        ("function f() { return 1; }", "annotate the function"),
        ("if (true) { function f() {} }", "top level"),
        ("const [x] = [1];", "destructuring"),
        ("const xs = [];", "empty array"),
        ("const v = console.log(1);", "void has no value"),
        ("let n = 2; n /= 2;", "integer division"),
        ("let n = 2; n ||= 2;", "unsupported operator"),
        ("let s = 'x'; s++;", "cannot increment"),
        ("const a = ['x']; a[0]++;", "cannot increment"),
        ("missing = 1;", "unknown name"),
        ("for (const x of 'x') {}", "needs an array"),
        ("for (let i; false; i++) {}", "initial value"),
        ("for (let i = 1; false; i /= 2) {}", "integer division"),
        ("throw 'oops';", "throw new Error"),
        ("parseInt('ff', 1);", "radix must be 0 or from 2 to 36"),
        ("Math.min();", "at least one"),
        ("Math.floor(1);", "unsupported Math"),
        ("Math.max(...[1]);", "spread arguments"),
        ("console.debug(1);", "unsupported console"),
        ("console.log?.(1);", "unsupported expression"),
        ("unknownFn();", "unknown function"),
        ("'x'.padStart(3);", "unsupported string method"),
        ("[1].reverse();", "unsupported array method"),
        ("[1].push(2);", "only array variables"),
        ("switch (1) {}", "unsupported statement"),
    ];
    let mut failures = Vec::new();
    for (statement, expected) in cases {
        let source = format!("// Unicode: λ\r\n{statement}\r\n");
        match typebash::compile(&source) {
            Ok(_) => failures.push(format!("accepted: {statement}")),
            Err(error) => {
                let (line, col) = error.line_col(&source);
                if line != 2 || col > statement.chars().count() || !error.message.contains(expected)
                {
                    failures.push(error.render("probe.ts", &source));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn cli(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_typebash"))
        .args(args)
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that fails before reading its input closes the pipe early.
    if let Err(e) = child.stdin.take().unwrap().write_all(input) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    child.wait_with_output().unwrap()
}

#[test]
fn build_preserves_output_on_error() {
    let name = format!("probe {}.sh", std::process::id());
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(&name);
    let args = ["build", "-", "-o", &name];
    let input = b"console.log(42);";
    let good = cli(&args, input);
    assert!(good.status.success() && good.stdout.is_empty() && good.stderr.is_empty());
    let expected = typebash::compile("console.log(42);").unwrap();
    assert_eq!(cli(&["build", "-"], input).stdout, expected.as_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(path.metadata().unwrap().permissions().mode() & 0o100, 0);
    }
    let bad = cli(&args, b"const x = 1 / 2;");
    assert_eq!(bad.status.code(), Some(2));
    assert!(bad.stderr.starts_with(b"-:1:"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn cli_status_and_streams() {
    for flag in ["-h", "--help", "-V", "--version"] {
        let result = cli(&[flag], b"");
        assert!(result.status.success() && !result.stdout.is_empty() && result.stderr.is_empty());
    }
    for args in [
        vec![],
        vec!["check"],
        vec!["build"],
        vec!["run"],
        vec!["build", "-", "-o", "."],
    ] {
        let result = cli(&args, b"console.log(1);");
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty() && !result.stderr.is_empty());
    }
    let result = cli(&["check", "-"], &[0xff]);
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stderr.starts_with(b"typebash: stdin:"));
    let result = cli(
        &["run", "-", "two words"],
        b"console.log(process.argv[2]); process.exit(17);",
    );
    assert_eq!(result.status.code(), Some(17));
    assert_eq!(result.stdout, b"two words\n");
    assert!(result.stderr.is_empty());
}
