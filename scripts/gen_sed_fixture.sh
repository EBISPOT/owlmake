#!/usr/bin/env bash
# Record what GNU sed prints and answers for the command lines of
# tests/fixtures/sed/cases, each run by `sh` in a copy of its own of
# tests/fixtures/sed/files:
#
#   scripts/gen_sed_fixture.sh
#
# writes tests/fixtures/sed/expect: for each line `$ LINE`, what it prints with ` ` ahead of
# it (`!` ahead of what it says on stderr, up to its first line), and the exit status; and
# tests/fixtures/sed/SED_VERSION. What it prints is written as Python writes a string where
# a line of it holds a character that is not printed. tests/sed.rs runs the same lines over
# owlmake's sed.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures/sed"
sed --version | sed -n 1p > "$here/SED_VERSION"
grep -q GNU "$here/SED_VERSION" || { echo "the sed here is not GNU's" >&2; exit 1; }
export LC_ALL=C.UTF-8
python3 - "$here" <<'P' > "$here/expect"
import shutil, subprocess, sys, tempfile
here, line = sys.argv[1], ""
for part in open(here + "/cases", encoding="utf-8").read().split("\n"):
    # A line whose quotes are open goes on in the next one.
    line = line + "\n" + part if line else part
    if line.startswith("#"):
        line = ""
        continue
    # `"'"'"` is how the quote itself stands in one.
    if line.replace("'\"'\"'", "").count("'") % 2:
        continue
    if line:
        with tempfile.TemporaryDirectory() as copy:
            shutil.copytree(here + "/files", copy + "/files")
            run = subprocess.run(["sh", "-c", line], capture_output=True, stdin=subprocess.DEVNULL, cwd=copy + "/files")
        print("$ " + line.replace("\n", "\n> "))
        out = run.stdout.decode(errors="backslashreplace")
        for text in out.split("\n")[: -1 if out.endswith("\n") else None] if out else []:
            print(" " + "".join(c if c == "\t" or c.isprintable() else "\\x%02x" % ord(c) for c in text))
        if out and not out.endswith("\n"):
            print("(no newline at the end)")
        for text in run.stderr.decode().split("\n")[:1]:
            if text:
                print("!" + text)
        print("exit", run.returncode)
    line = ""
P
echo "recorded $(grep -c '^\$ ' "$here/expect") command lines from $(cat "$here/SED_VERSION")"
