#!/usr/bin/env python3
"""Keeps the app's version in one step.

  bump_version.py patch|minor|major [--dry-run]   raise the version in all three files, print the new one
  bump_version.py --check X.Y.Z                    fail unless all three files say X.Y.Z

The three files are package.json, src-tauri/tauri.conf.json and the workspace version in Cargo.toml.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
JSON_VERSION = re.compile(r'("version"\s*:\s*")([^"]+)(")')
FILES = [ROOT / "package.json", ROOT / "src-tauri" / "tauri.conf.json", ROOT / "Cargo.toml"]
SEMVER = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")


def cargo_version(text):
    """The `version = "x"` line under [workspace.package]."""
    section = re.search(r"^\[workspace\.package\]\s*$", text, re.M)
    if not section:
        raise SystemExit("Cargo.toml has no [workspace.package] section.")
    line = re.compile(r'^(version\s*=\s*")([^"]+)(")', re.M).search(text, section.end())
    if not line:
        raise SystemExit("Cargo.toml has no workspace version.")
    return line


def read_versions():
    out = {}
    for path in FILES:
        text = path.read_text()
        match = cargo_version(text) if path.suffix == ".toml" else JSON_VERSION.search(text)
        if not match:
            raise SystemExit(f"{path.relative_to(ROOT)} has no version.")
        out[path] = match.group(2)
    return out


def next_version(current, level):
    m = SEMVER.match(current)
    if not m:
        raise SystemExit(f"'{current}' is not a plain X.Y.Z version.")
    major, minor, patch = map(int, m.groups())
    if level == "major":
        return f"{major + 1}.0.0"
    if level == "minor":
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def write_version(version):
    for path in FILES:
        text = path.read_text()
        match = cargo_version(text) if path.suffix == ".toml" else JSON_VERSION.search(text)
        path.write_text(text[: match.start(2)] + version + text[match.end(2) :])


def main(argv):
    if len(argv) == 3 and argv[1] == "--check":
        versions = read_versions()
        wrong = {str(p.relative_to(ROOT)): v for p, v in versions.items() if v != argv[2]}
        if wrong:
            raise SystemExit(f"Expected {argv[2]} everywhere, but found: {wrong}")
        print(argv[2])
        return
    if len(argv) not in (2, 3) or argv[1].lstrip("-") not in ("patch", "minor", "major") or (len(argv) == 3 and argv[2] != "--dry-run"):
        raise SystemExit(__doc__)
    level = argv[1].lstrip("-")
    versions = read_versions()
    if len(set(versions.values())) != 1:
        raise SystemExit(f"The three files disagree: { {str(p.relative_to(ROOT)): v for p, v in versions.items()} }. Make them match first.")
    new = next_version(next(iter(versions.values())), level)
    if len(argv) == 2:
        write_version(new)
    print(new)


if __name__ == "__main__":
    main(sys.argv)
