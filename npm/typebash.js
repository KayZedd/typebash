#!/usr/bin/env node
// Runs the typebash binary from the package for this platform, which npm
// installs as an optional dependency.
"use strict";
const { spawnSync } = require("node:child_process");

const pkg = `typebash-${process.platform}-${process.arch}`;
let bin;
try {
  bin = require.resolve(`${pkg}/bin/typebash`);
} catch {
  console.error(
    `typebash: no binary for ${process.platform}-${process.arch} (package ${pkg}).\n` +
      "Prebuilt binaries cover Linux and macOS on x64 and arm64; elsewhere run: cargo install typebash",
  );
  process.exit(1);
}
const r = spawnSync(bin, process.argv.slice(2), { stdio: "inherit" });
if (r.error) {
  console.error(`typebash: ${r.error.message}`);
  process.exit(1);
}
if (r.signal) {
  process.kill(process.pid, r.signal);
}
process.exit(r.status ?? 1);
