"""Check new Rust lines using the syntax tree or cargo clippy --message-format=json."""
import json
import re
import subprocess
import sys
from collections import defaultdict


LINTS = {
    "clippy::await_holding_lock",
    "clippy::clone_on_copy",
    "clippy::redundant_clone",
    "clippy::unwrap_used",
    "clippy::expect_used",
    "clippy::let_underscore_must_use",
    "unused_must_use",
}


def added_lines(base):
    diff = subprocess.check_output([
        "git", "-c", "core.quotePath=false", "diff", "--no-color", "--no-ext-diff",
        "--no-renames", "-U0", base, "--", "*.rs"
    ]).decode("utf-8")
    new = defaultdict(set)
    path = None
    for line in diff.splitlines():
        if line.startswith("+++ b/"):
            path = line[6:].rstrip("\t")
        elif path and line.startswith("@@ "):
            start, length = re.search(r"\+(\d+)(?:,(\d+))? @@", line).groups()
            new[path].update(range(int(start), int(start) + int(length or 1)))
    return new


def lock_acquisition(span):
    expr = "\n".join(line["text"][line["highlight_start"] - 1:line["highlight_end"] - 1]
                     for line in span["text"])
    return re.search(r"\.(?:read|write|lock)\(\)\s*\.(?:unwrap|expect)\([^()]*\)$", expr)


def check(lines, added):
    failures = set()
    finished = False
    for line in lines:
        item = json.loads(line)
        if item["reason"] == "build-finished":
            finished = item["success"]
        if item["reason"] != "compiler-message":
            continue
        msg = item["message"]
        if msg["level"] == "error":
            print(msg["rendered"], file=sys.stderr)
            continue
        code = (msg["code"] or {}).get("code")
        if code not in LINTS:
            continue
        spans = [s for s in msg["spans"] if s["is_primary"]]
        if code == "clippy::await_holding_lock":
            # An existing lock can become unsafe when only the await is new.
            spans.extend(s for note in msg["children"] for s in note["spans"])
        for span in spans:
            path = span["file_name"].replace("\\", "/")
            if not added.get(path, set()).intersection(range(span["line_start"], span["line_end"] + 1)):
                continue
            if code in {"clippy::unwrap_used", "clippy::expect_used"} and lock_acquisition(span):
                continue
            failures.add(msg["rendered"])
    for failure in sorted(failures):
        print(failure, file=sys.stderr)
    if not finished:
        sys.exit("Clippy did not finish successfully")
    if failures:
        sys.exit(f"{len(failures)} new Rust lint violation(s)")


if __name__ == "__main__":
    added = added_lines(sys.argv[1])
    if sys.argv[2:] == ["--syntax"]:
        rows = "".join(f"{path}\t{' '.join(map(str, lines))}\n"
                       for path, lines in added.items() if lines)
        if rows:
            result = subprocess.run([
                "cargo", "run", "--quiet", "--locked", "--target-dir", "target/rust-rules",
                "--manifest-path", ".github/scripts/rust_rules/Cargo.toml",
            ], input=rows.encode("utf-8"))
            sys.exit(result.returncode)
    else:
        check(sys.stdin, added)
