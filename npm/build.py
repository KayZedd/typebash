#!/usr/bin/env python3
"""Assemble the npm packages from the release archives.

    python3 npm/build.py --version 0.1.0 --archives DIR --out DIR

DIR holds the release archives typebash-v<version>-<target>.tar.gz. The output
has one directory per package: typebash (a launcher and the "typebash" module
types) and typebash-<os>-<cpu> for each target, holding its binary. Publish
the platform packages before typebash, which depends on them.
"""

import argparse
import json
import re
import shutil
import stat
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "https://github.com/KayZedd/typebash"

# Rust target -> (npm os, npm cpu). The Linux binaries are static (musl), so
# they run on glibc and musl systems alike.
TARGETS = {
    "x86_64-unknown-linux-musl": ("linux", "x64"),
    "aarch64-unknown-linux-musl": ("linux", "arm64"),
    "x86_64-apple-darwin": ("darwin", "x64"),
    "aarch64-apple-darwin": ("darwin", "arm64"),
}


def common(name, version, description):
    return {
        "name": name,
        "version": version,
        "description": description,
        "license": "MIT",
        "repository": {"type": "git", "url": f"git+{REPO}.git"},
        "homepage": REPO,
    }


def module_types(ambient):
    """typebash.d.ts declares the module "typebash" for files that copy it;
    a package's types file is the module itself."""
    head, sep, body = ambient.partition('declare module "typebash" {\n')
    if not sep or not body.rstrip().endswith("}"):
        raise ValueError('typebash.d.ts must end with one declare module "typebash" block')
    body = body.rstrip()[:-1]
    lines = [line.removeprefix("    ") for line in body.splitlines()]
    head = re.sub(r"^// Copy this file.*\n", "", head, flags=re.M)
    return head + "\n".join(lines).strip("\n") + "\n"


def binary(archive):
    with tarfile.open(archive) as tar:
        members = [m for m in tar.getmembers() if m.isfile() and Path(m.name).name == "typebash"]
        if len(members) != 1:
            raise ValueError(f"{archive}: expected one typebash binary, found {len(members)}")
        return tar.extractfile(members[0]).read()


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(data, str):
        path.write_text(data, encoding="utf-8")
    else:
        path.write_bytes(data)


def build(version, archives, out):
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?", version):
        raise ValueError(f"not a version: {version}")
    if out.exists():
        shutil.rmtree(out)
    license_text = (ROOT / "LICENSE").read_text(encoding="utf-8")
    platforms = {}
    for target, (os, cpu) in TARGETS.items():
        name = f"typebash-{os}-{cpu}"
        archive = archives / f"typebash-v{version}-{target}.tar.gz"
        if not archive.is_file():
            raise FileNotFoundError(archive)
        d = out / name
        manifest = common(name, version, f"The typebash binary for {os} {cpu}")
        manifest.update(os=[os], cpu=[cpu], files=["bin/typebash"], preferUnplugged=True)
        write(d / "package.json", json.dumps(manifest, indent=2) + "\n")
        write(d / "README.md", f"The `typebash` binary for {os} {cpu}. Install [typebash]({REPO}) instead.\n")
        write(d / "LICENSE", license_text)
        exe = d / "bin" / "typebash"
        write(exe, binary(archive))
        exe.chmod(exe.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        platforms[name] = version

    d = out / "typebash"
    cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    description = re.search(r'^description = "(.*)"$', cargo, re.M).group(1)
    manifest = common("typebash", version, description)
    manifest.update(
        keywords=["typescript", "bash", "shell", "compiler", "scripts"],
        bin={"typebash": "bin/typebash.js"},
        types="index.d.ts",
        files=["bin/typebash.js", "index.d.ts"],
        engines={"node": ">=18"},
        optionalDependencies=platforms,
    )
    write(d / "package.json", json.dumps(manifest, indent=2) + "\n")
    write(d / "README.md", (ROOT / "README.md").read_text(encoding="utf-8"))
    write(d / "LICENSE", license_text)
    write(d / "index.d.ts", module_types((ROOT / "typebash.d.ts").read_text(encoding="utf-8")))
    shim = d / "bin" / "typebash.js"
    write(shim, (ROOT / "npm" / "typebash.js").read_text(encoding="utf-8"))
    shim.chmod(0o755)
    return [*platforms, "typebash"]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", required=True)
    parser.add_argument("--archives", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    for name in build(args.version, args.archives, args.out):
        print(name)


if __name__ == "__main__":
    main()
