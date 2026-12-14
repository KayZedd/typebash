# Sandbox scenarios

Run from the repository root on Linux with unprivileged user namespaces,
Bubblewrap, Python 3.9+, util-linux (prlimit), Bash 4.4+, GNU coreutils and grep.

```sh
cargo build --locked
python3 tests/sandbox.py
python3 tests/sandbox.py -k files_merge
```

The runner builds each selected TypeScript script once with the local debug
CLI. Each JSON case gets a fresh Bubblewrap process with separate namespaces
(including network and PID), read-only system tools and script, a minimal
environment and a writable temporary directory at /work. Limits are 2 seconds
wall time, 1 CPU second per process, 256 MiB address space per process and
1 MiB per regular file. Missing sandbox support fails the run. Use reviewed
fixtures only. Compilation runs on the host and there is no aggregate disk
or process quota.

Add a .ts file and a matching .json array. Each case needs a descriptive
name. Optional args, env, stdin and before supply inputs. The runner compares
exit, stdout, stderr and after exactly, including trailing newlines. Strings
use UTF-8. Defaults are exit 0, empty streams, no arguments, no extra environment
variables and an empty directory. Both before and after map flat filenames
to complete file contents. Include unchanged files in after. Extra files,
directories and symbolic links fail the case.

For example, a script that copies stdin to a file and prints its name could use

```json
[
  {
    "name": "preserve trailing newline",
    "stdin": "hello\n",
    "after": {"message.txt": "hello\n"},
    "stdout": "message.txt\n"
  }
]
```
