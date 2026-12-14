# Changelog

## 0.1.0

First release.

- Compiles a typed subset of TypeScript (numbers, strings, booleans, number and string
  arrays, functions, loops) to one standalone bash script.
- `` $`...` `` and `` ok`...` `` command templates: every value is one argument, quoted for
  where it lands; strings are refused in `$(( ))`, `[[ ]]` and heredocs.
- `set -euo pipefail` and `inherit_errexit`: failures stop the script inside functions,
  conditions and `$( )`.
- Local imports, `import { name } from "./lib.ts"`, bundled into the one script.
- Code bash cannot run the way JavaScript would is a compile error at the line.
- `typebash build`, `run`, `check` and `types`; an agent skill in `skills/typebash`.
- Prebuilt binaries for Linux and macOS, x86-64 and ARM64.
