#!/usr/bin/env bash
# Record what the `sssom-cli` of an ODK release writes for the command lines of
# tests/fixtures/sssom-cli/commands.json, in odk-RELEASE.txt beside it: for each, by its name,
# standard output and then each file it leaves in `out`, or that it fails.
#
#   scripts/gen_sssom_cli_fixture.sh [RELEASE...]
#
# The identifier a set without one is given is a random one, which is recorded as the one
# owlmake gives. Needs docker, for the images of the releases. tests/sssom.rs holds
# `om sssom transform` to the records.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -gt 0 ] || set -- 1.6 1.6.1 1.7
for release in "$@"; do
    docker run --rm -i -v "$here/tests/fixtures:/fixtures:ro" --entrypoint python3 \
        "obolibrary/odkfull:v$release" -I - > "$here/tests/fixtures/sssom-cli/odk-$release.txt" <<'IN_IMAGE'
import concurrent.futures, json, pathlib, re, shutil, subprocess, sys, tempfile

fixtures = pathlib.Path("/fixtures")


def record(case):
    with tempfile.TemporaryDirectory() as directory:
        for name in ("sssom-cli", "sssom-commands", "sssom-plugin"):
            shutil.copytree(fixtures / name, f"{directory}/{name}")
        cwd = pathlib.Path(directory, "sssom-cli")
        (cwd / "out").mkdir()
        given = open(cwd / case["stdin"], "rb") if "stdin" in case else subprocess.DEVNULL
        run = subprocess.run(["sssom-cli", *case["args"]], cwd=cwd, stdin=given, capture_output=True)
        if run.returncode != 0:
            return f"=== {case['name']} fails\n".encode()
        text = f"=== {case['name']}\n".encode() + run.stdout
        for file in sorted((cwd / "out").iterdir()):
            text += f"=== {case['name']}: {file.name}\n".encode() + file.read_bytes()
        return re.sub(rb"(http://sssom.invalid/)[0-9a-f-]{36}", rb"\1owlmake", text)


with concurrent.futures.ThreadPoolExecutor() as pool:
    for text in pool.map(record, json.loads((fixtures / "sssom-cli/commands.json").read_text())):
        sys.stdout.buffer.write(text)
IN_IMAGE
done
