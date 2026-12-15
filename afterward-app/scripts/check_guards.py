#!/usr/bin/env python3
"""Keeps risky code in the places that already have it.

Afterward deletes files and runs other programs, and promises to make no network requests. Each rule below counts
matching lines per file. guards-baseline.json says how many each file may have, so a new call in a new place fails
until someone adds it to the baseline, where a reviewer sees it.

  check_guards.py            fail when a file has more than its allowance
  check_guards.py --update   lower allowances after calls are removed; it never raises one

Test code (tests/ folders and anything from `#[cfg(test)]` to the end of a file) is not counted.
"""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
BASELINE = ROOT / "scripts" / "guards-baseline.json"
RUST = ("crates/*/src/**/*.rs", "src-tauri/src/**/*.rs")

RULES = {
    "delete": (RUST, r"\b(remove_dir_all|remove_dir|remove_file|trash::delete(_all)?)\b",
               "Deleting belongs behind the checks in safety.rs: preview first, and the vault for unsaved work."),
    "spawn": (RUST, r"\bCommand::new\b",
              "Run programs from a module that already does, and never build a command from untrusted text."),
    "network": (RUST, r"\b(TcpStream|TcpListener|UdpSocket|reqwest|ureq|hyper::)",
                "The app makes no network requests (SECURITY.md)."),
    "colour": (("src/screens/**/*.css",), r"#[0-9a-fA-F]{3,8}\b",
               "Use a colour variable from src/styles.css so light and dark both follow."),
}


def count(text, pattern, rust):
    if rust:
        text = text.split("#[cfg(test)]", 1)[0]
    lines = (line for line in text.splitlines() if not (rust and line.lstrip().startswith("//")))
    return sum(1 for line in lines if re.search(pattern, line))


def measure(root=ROOT):
    found = {}
    for name, (globs, pattern, _) in RULES.items():
        files = {}
        for glob in globs:
            for path in sorted(root.glob(glob)):
                n = count(path.read_text(encoding="utf-8"), pattern, path.suffix == ".rs")
                if n:
                    files[path.relative_to(root).as_posix()] = n
        found[name] = files
    return found


def over(found, allowed):
    return [(rule, file, n, allowed.get(rule, {}).get(file, 0))
            for rule, files in found.items() for file, n in files.items() if n > allowed.get(rule, {}).get(file, 0)]


def lowered(found, allowed):
    return {rule: {file: min(n, found.get(rule, {}).get(file, 0)) for file, n in files.items() if found.get(rule, {}).get(file, 0)}
            for rule, files in allowed.items()}


def main(argv):
    found = measure()
    if not BASELINE.exists():
        if argv != ["--update"]:
            print(f"{BASELINE.name} is missing.", file=sys.stderr)
            return 1
        allowed = found
    else:
        allowed = json.loads(BASELINE.read_text())
    if argv == ["--update"]:
        BASELINE.write_text(json.dumps(lowered(found, allowed), indent=2, sort_keys=True) + "\n")
        return 0
    problems = over(found, allowed)
    for rule, file, n, limit in problems:
        print(f"{file}: {n} '{rule}' lines, at most {limit}. {RULES[rule][2]}", file=sys.stderr)
    if problems:
        print(f"If this is intended, raise the number in scripts/{BASELINE.name} in the same change.", file=sys.stderr)
    elif lowered(found, allowed) != allowed:
        print("Some allowances are higher than needed; run scripts/check_guards.py --update.")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
