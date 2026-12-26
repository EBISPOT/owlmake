#!/usr/bin/env bash
# Record what GNU grep prints and answers for the command lines of
# tests/fixtures/grep/cases, each run by `sh` in tests/fixtures/grep/files:
#
#   scripts/gen_grep_fixture.sh
#
# writes tests/fixtures/grep/expect: for each line `$ LINE`, what it prints with ` `
# ahead of it (`!` ahead of what it says on stderr, up to its first line), and the exit
# status; and tests/fixtures/grep/GREP_VERSION. tests/grep.rs runs the same lines over
# owlmake's grep.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/grep"
grep --version | sed -n 1p > "$here/GREP_VERSION"
command grep -q GNU "$here/GREP_VERSION" || { echo "the grep here is not GNU's" >&2; exit 1; }
cd "$here/files"
export LC_ALL=C.UTF-8
python3 - "$here/cases" <<'P' > "$here/expect"
import subprocess, sys
line = ""
for part in open(sys.argv[1], encoding="utf-8").read().split("\n"):
    # A line whose quotes are open goes on in the next one.
    line = line + "\n" + part if line else part
    if line.count("'") % 2:
        continue
    if line and not line.startswith("#"):
        run = subprocess.run(["sh", "-c", line], capture_output=True, stdin=subprocess.DEVNULL)
        out = run.stdout.decode()
        print("$ " + line.replace("\n", "\n> "))
        for text in out.split("\n")[: -1 if out.endswith("\n") else None] if out else []:
            print(" " + text)
        for text in run.stderr.decode().split("\n")[:1]:
            if text:
                print("!" + text)
        print("exit", run.returncode)
    line = ""
P
echo "recorded $(command grep -c '^\$ ' "$here/expect") command lines from $(cat "$here/GREP_VERSION")"
