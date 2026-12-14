---
name: typebash
description: Write shell scripts as typed TypeScript and compile them to standalone bash with the typebash CLI. Use when asked to write, fix or port a bash/sh script, deploy script, CI step, Dockerfile entrypoint, Makefile helper or install script, or when a script must run where only bash exists (no Node). Also use when a repo has *.ts files importing from "typebash".
---

# typebash

typebash compiles a typed subset of TypeScript into readable bash with `set -euo pipefail`. Write the
`.ts`, compile it, ship the `.sh`. The output needs only bash 4.4+.

## Setup

```sh
command -v typebash || cargo install typebash   # or: npm install --save-dev typebash
typebash types > typebash.d.ts   # once per folder, so tsc and editors know the module (not needed with npm)
```

## Loop

1. Write `script.ts`.
2. `typebash check script.ts` compiles without running. Errors print as
   `file:line:col: error: message` with a caret; each message says what to write instead.
3. `typebash run script.ts arg1 arg2` runs it now.
4. `typebash build script.ts -o script.sh` writes the executable script to commit or ship.

Commit the `.ts`; commit the `.sh` too when the target has no typebash.

## Shape of a script

```ts
import { $, ok, env } from "typebash";

const registry = env.require("REGISTRY");        // stops if unset or empty
const tag = env.get("TAG", "latest");
const args = process.argv.slice(2);              // script arguments
const services = args.length > 0 ? [...args] : ["api", "worker"];

function exists(path: string): boolean {
    return ok`test -e ${path}`;                  // exit status 0 -> true
}

for (const service of services) {
    if (!exists(`./${service}`)) {
        throw new Error(`missing ./${service}`); // prints Error: ..., exit 1
    }
    $`docker build -t ${registry}/${service}:${tag} ./${service}`;
}
const sha = $`git rev-parse --short HEAD`;       // stdout as a string
console.log(`built ${services.length} images at ${sha}`);
```

## Commands

- `` $`...` `` as a statement runs a command; a non-zero exit stops the script.
- `` $`...` `` as a value returns stdout without trailing newlines.
- `` ok`...` `` returns whether the command exited 0. Use it for anything allowed to fail.
- Literal text is shell syntax: pipes, `&&`, redirects and `2>/dev/null` work.
- Each `${value}` becomes exactly one argument, even with spaces or `$(...)` inside. Never add
  quotes around it for safety; it is already quoted.
- An array `${xs}` becomes one argument per element and must stand alone: `` $`rm ${files}` ``.
  To glue it into one word, use `${xs.join(",")}`.

## The subset

- Types: `number` (integers only), `string`, `boolean`, `string[]`, `number[]`.
- `let`/`const` with an initial value, `if`, `while`, `for (;;)`, `for...of`, `break`, `continue`,
  ternary, template literals, `&&`, `||`, `??`.
- Top-level `function`s with typed parameters and return types. Arrays are passed by
  reference: pushing to a parameter changes the caller's array.
- `console.log`/`error`, `process.exit`, `process.argv`, `process.env.NAME`.
- `parseInt` (radix 2 to 36), `Number` (also `0x`/`0o`/`0b` and exponents), `String`,
  `Math.trunc`/`abs`/`min`/`max`.
- String methods: `length`, `[i]`, `slice`, `indexOf`, `includes`, `startsWith`, `endsWith`,
  `split`, `replace`, `replaceAll`, `repeat`, `trim`, `toUpperCase`, `toLowerCase`.
- Array methods: `length`, `[i]`, `push`, `pop`, `join`, `slice`, `includes`, `indexOf`,
  `[...a, ...b]`.

ES modules between local files work: named, `as`, default and `* as` imports, export lists,
`export *` and `export * as`. Each file keeps its own names; the output is still one script.
Use a namespace through its members (`log.info(...)`), not as a value. Not available: objects,
classes, closures, `map`/`filter`/callbacks, async, floats, boolean arrays, npm packages. Use a
`for...of` loop where you would reach for `map` or `filter`.

## Fixing compile errors

| Error mentions | Write instead |
| --- | --- |
| `Math.trunc(a / b)` | integer division as `Math.trunc(a / b)` |
| `only integers` | scale to integers (cents, milliseconds) |
| `write [...name] to copy` | `const b = [...a]` |
| `give x an initial value` | `let x = ""` or `let n = 0` |
| `shadowing is not supported` | a different name for the inner variable |
| `` `<` needs numbers `` | compare strings with `===` / `!==` only |
| `an array must be a separate argument` | `${xs.join(" ")}` or a space around `${xs}` |
| `only imports from "typebash" and from relative paths` | copy what you need from the package into a local file |
| `changes this array` / `assigns it a new array` / `may assign this array a new value` | call the function in its own statement first, then use the array |
| `not a choice between arrays` | `if (c) f(a); else f(b);` |
| `is not exported by` | add `export` to the declaration in that file, or fix the name |
| `the namespace itself is not a value` | use a member: `ns.name` |
| `a heredoc with a quoted delimiter` | leave the delimiter unquoted: `<<EOF` |
| `loop over it by name` | `for (const x of a)` instead of a ternary or call as the source |

## Behaviour to keep in mind

- Reading outside an array, including a negative index, stops the script; check `.length` first.
  Writes must hit an existing index or `.length` (no gaps); the value of `pop()` on an empty
  array stops the script.
- `a && b` / `a || b` with different types only work as conditions; for a value write a ternary.
- Lengths count characters in the current locale; non-ASCII text needs a UTF-8 locale.
- `Number()`/`parseInt()` of a non-number or a fraction stops the script (no `NaN`); numbers are
  64-bit integers.
- `${value}` is one argument, but a value starting with `-` is still an option: write
  `` $`rm -- ${file}` ``.
- In `$(( ))` and `[[ ]]` only numbers interpolate; test strings with `` ok`test -n ${s}` `` or
  compare in TypeScript. In a heredoc with a plain delimiter (`<<EOF`) values are inserted as text.
