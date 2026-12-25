#!/usr/bin/env bash
# Record what the real `ontology-release-runner` writes for the fixtures under
# tests/fixtures/release-runner.
#
#   scripts/gen_release_runner_fixture.sh [<name> ...]      (default: every fixture)
#
# A fixture is a directory holding
#
#   tree/     the files the command is run among; its output directory is `out`,
#             and a fixture may hold one from before
#   args      the command's arguments, one a line, but for `--outdir out`
#   says      what owlmake says on stderr where the command fails, one a line
#
# and this script writes, from the runner of obolibrary/odkfull (`$IMAGE`) run
# twice over copies of the tree,
#
#   expect-exit     the exit status
#   expect-list     what `out` holds after the run, one a line: a folder with a
#                   `/` at its end, a file by its path, and a file with the bytes
#                   of another as `PATH = OTHER`
#   expect/         the files of the list that are no copies
#
# Two things the runner takes from the clock are written as they are held to:
# the day of the run as DATE, in names and in text, and the number in the IRI of
# a module (`owlapi:ontology<nanoseconds>`) as 1. The two runs must agree on
# everything else but the order of what a `.json` lists, which the runner takes
# from object identities; the test compares those files without it.
#
# tests/release_runner.rs holds owlmake to those files.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
fixtures="$here/tests/fixtures/release-runner"
image="${IMAGE:-obolibrary/odkfull:latest}"
names=("$@")
if [ "${#names[@]}" -eq 0 ]; then
  for d in "$fixtures"/*/; do names+=("$(basename "$d")"); done
fi

work="$(mktemp -d)"
trap 'docker run --rm -v "$work:/work" "$image" sh -c "rm -rf /work/*" >/dev/null 2>&1; rm -rf "$work"' EXIT
for name in "${names[@]}"; do
  for run in 1 2; do
    mkdir -p "$work/$name/$run"
    cp -r "$fixtures/$name/tree/." "$work/$name/$run/"
  done
  cp "$fixtures/$name/args" "$work/$name/args"
done
cat > "$work/run.sh" <<'RUN'
cd "/work/$1"
mapfile -t args < args
for run in 1 2; do
  (cd "$run" && ontology-release-runner "${args[@]}" --outdir out > "../$run.log" 2>&1; echo $? > "../$run.exit")
done
RUN
docker run --rm -v "$work:/work" "$image" \
  sh -c 'cd /work && ls -d */ | tr -d / | xargs -P 4 -n 1 bash /work/run.sh && chmod -R a+rX /work'

python3 -I - "$work" "$fixtures" "${names[@]}" <<'RECORD'
import datetime, json, os, re, shutil, sys
work, fixtures, names = sys.argv[1], sys.argv[2], sys.argv[3:]
today = datetime.date.today().isoformat()

def held(root):
    """Every folder and file under `root`, by its path, the clock taken out."""
    found = {}
    for at, folders, files in os.walk(root):
        for name in folders:
            path = os.path.relpath(os.path.join(at, name), root).replace(today, "DATE")
            found[path + "/"] = None
        for name in files:
            file = os.path.join(at, name)
            text = open(file, "rb").read().replace(today.encode(), b"DATE")
            path = os.path.relpath(file, root).replace(today, "DATE")
            found[path] = re.sub(rb"owlapi:ontology\d+", b"owlapi:ontology1", text)
    return found

def unordered(value):
    if isinstance(value, dict):
        return {key: unordered(v) for key, v in value.items()}
    if isinstance(value, list):
        return sorted((unordered(v) for v in value), key=lambda v: json.dumps(v, sort_keys=True))
    return value

def alike(path, a, b):
    return a == b or (path.endswith(".json") and unordered(json.loads(a)) == unordered(json.loads(b)))

for name in names:
    one, two = (held(os.path.join(work, name, run, "out")) for run in "12")
    differ = sorted(p for p in one.keys() | two.keys() if p not in one or p not in two or not alike(p, one[p], two[p]))
    if differ:
        print(f"{name}: two runs differ in {', '.join(differ)}")
    fixture = os.path.join(fixtures, name)
    shutil.rmtree(os.path.join(fixture, "expect"), ignore_errors=True)
    lines, first = [], {}
    for path in sorted(one, key=lambda p: (p.startswith("releases/"), p)):
        text = one[path]
        if text is None:
            lines.append(path)
        elif text and text in first:
            lines.append(f"{path} = {first[text]}")
        else:
            first[text] = path
            lines.append(path)
            to = os.path.join(fixture, "expect", path)
            os.makedirs(os.path.dirname(to), exist_ok=True)
            open(to, "wb").write(text)
    open(os.path.join(fixture, "expect-list"), "w").write("".join(line + "\n" for line in lines))
    shutil.copy(os.path.join(work, name, "1.exit"), os.path.join(fixture, "expect-exit"))
    print(f"{name}: exit {open(os.path.join(fixture, 'expect-exit')).read().strip()}, {len(lines)} entries")
RECORD
