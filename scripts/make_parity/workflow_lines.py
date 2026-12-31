#!/usr/bin/env python3
"""Say with `om make -n`, from the plan alone, what each `make` line of the repositories' workflows would do.

    workflow_lines.py run OM REPOS OUT [NAME…] [--jobs N]
    workflow_lines.py compare BEFORE AFTER
    workflow_lines.py collect REPOS

`workflow_lines.json` holds the lines as the workflows write them, by repository, with the file each is in, what
its job sets in the environment, and the repository and the commit they were read at. REPOS holds a checkout of
each under its name, as for `plans.sh`; `collect` reads the lines off them again, prints how they differ from the
file, and writes nothing.

`run` plans a copy of each checkout with OM, takes every Makefile and ODK yaml out of it, and gives the binary
each line with every target and assignment it has: once in a bare environment, and once in a GitHub runner's
inside the ODK's image. What a workflow works out (`${{ … }}`) is a date in a line and `main` in a variable. The
exit status and what was printed go to OUT/NAME.json, but for the times of the log lines. `compare` tells which
runs of two such folders differ. A date is in what some lines print, so both sides are run on one day.
"""
import glob
import json
import multiprocessing
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
LINES = os.path.join(HERE, "workflow_lines.json")
EXPRESSION = r"\$\{\{[^}]*\}\}"
RUNNER = {
    "CI": "true", "GITHUB_ACTIONS": "true", "GITHUB_ACTION": "__run", "GITHUB_REPOSITORY": "o/r", "GITHUB_TOKEN": "x",
    "GITHUB_REF": "refs/heads/main", "GITHUB_WORKSPACE": "/github/workspace", "RUNNER_OS": "Linux",
    "ROBOT_JAVA_ARGS": "-Xmx8G", "JAVA_OPTS": "-Xmx8G", "ODK_VERSION": "v1.6",
}
# What a step before the line writes for it.
SET_BEFORE = {"PREV_VERSION": "v3.60.0", "RELEASE_DATE": "2024-01-15"}


def is_configuration(name):
    return name in ("Makefile", "run.sh") or name.endswith(("-odk.yaml", ".Makefile", ".mk"))


def as_typed(line, om):
    """The command of `line` for a shell, and what a `docker run` in it sets."""
    line = re.sub(r"\s*>\s*\S+$", "", re.sub(EXPRESSION, "2024-01-01", line))
    of_docker = dict(re.findall(r"-e (\w+)='([^']*)'", line)) if line.startswith("docker") else {}
    return f"{om} make -n " + re.search(r"(?:^|\s|/)make\s(.*)$", line).group(1), of_docker


def one_repository(job):
    om, repos, out, name = job
    work = tempfile.mkdtemp()
    tree = os.path.join(work, "r")
    shutil.copytree(os.path.join(repos, name), tree, symlinks=True, ignore=shutil.ignore_patterns(".git"))
    subprocess.run(["git", "init", "-q"], cwd=tree)
    at = os.path.join(tree, "src/ontology")
    bare = {"PATH": os.environ["PATH"], "HOME": work, "LANG": "C.UTF-8"}
    planned = subprocess.run([om, "make", "--regenerate", "--plan-only"], cwd=at, env=bare, capture_output=True, text=True)
    for folder, _, files in os.walk(tree):
        for file in filter(is_configuration, files):
            os.remove(os.path.join(folder, file))
    said = lambda text: re.sub(r"\[\d\d:\d\d:\d\d\]", "[T]", text.replace(work, "{tree}").replace(om, "om"))
    results = []
    for entry in json.load(open(LINES))[name]["lines"]:
        command, of_docker = as_typed(entry["line"], om)
        of_the_job = {k: re.sub(EXPRESSION, "main", str(v)) for k, v in entry.get("env", {}).items()}
        for where, env in (("bare", {}), ("runner", RUNNER | of_the_job)):
            env = {**bare, **env, **of_docker, **SET_BEFORE}
            done = subprocess.run(["bash", "-c", command], cwd=at, env=env, capture_output=True, text=True, errors="replace")
            results.append({"line": entry["line"], "env": where, "status": done.returncode, "out": said(done.stdout), "err": said(done.stderr)})
    with open(os.path.join(out, name + ".json"), "w") as f:
        json.dump(results, f, indent=1)
    shutil.rmtree(work, ignore_errors=True)
    failed = sum(r["status"] != 0 for r in results)
    return f"{name}: plan exit {planned.returncode}, {len(results)} runs, {failed} exit with another status than 0"


def compare(before, after):
    runs = differ = 0
    for at in sorted(glob.glob(os.path.join(before, "*.json"))):
        beside = os.path.join(after, os.path.basename(at))
        if not os.path.exists(beside):
            print("not in", after, "::", os.path.basename(at))
            continue
        for a, b in zip(json.load(open(at)), json.load(open(beside)), strict=True):
            runs += 1
            what = [k for k in ("status", "out", "err") if a[k] != b[k]]
            if what:
                differ += 1
                print(os.path.basename(at)[:-5], a["env"], ", ".join(what), a["status"], b["status"], "::", a["line"][:140])
    print(f"{runs} runs, {differ} differ")


def collected(repo):
    """The lines of the workflows of the checkout `repo` that run `make`: each once for what its job sets, with
    the first file that has it."""
    import yaml
    out = {}
    for path in sorted(glob.glob(os.path.join(repo, ".github/workflows/*.y*ml"))):
        workflow = yaml.safe_load(open(path))
        for job in (workflow.get("jobs") or {}).values():
            for step in job.get("steps") or []:
                env = {**(workflow.get("env") or {}), **(job.get("env") or {}), **(step.get("env") or {})}
                for line in (step.get("run") or "").replace("\\\n", " ").split("\n"):
                    for part in map(str.strip, re.split(r"&&|;|\|\|", line)):
                        runs_make = re.search(r"(^|\s|/)make(\s|$)", part) and not part.startswith(("#", "echo", "apt", "sudo"))
                        if runs_make:
                            entry = {"file": os.path.basename(path), "line": part, **({"env": env} if env else {})}
                            out.setdefault(what_runs(entry), entry)
    return list(out.values())


def what_runs(entry):
    return entry["line"], json.dumps(entry.get("env", {}), sort_keys=True)


def main():
    jobs = int(sys.argv.pop(sys.argv.index("--jobs") + 1)) if "--jobs" in sys.argv else 4
    what, *given = [a for a in sys.argv[1:] if a != "--jobs"] or ["--help"]
    if what == "run" and len(given) >= 3:
        om, repos, out, *names = given
        os.makedirs(out, exist_ok=True)
        todo = [(os.path.abspath(om), repos, out, name) for name in names or json.load(open(LINES))]
        with multiprocessing.Pool(jobs) as pool:
            for said in pool.imap_unordered(one_repository, todo):
                print(said, flush=True)
    elif what == "compare" and len(given) == 2:
        compare(*given)
    elif what == "collect" and len(given) == 1:
        for name, held in json.load(open(LINES)).items():
            there = collected(os.path.join(given[0], name))
            now, then = ({what_runs(entry): entry for entry in lines} for lines in (there, held["lines"]))
            for k in now.keys() - then.keys():
                print(name, "has now ::", json.dumps(now[k]))
            for k in then.keys() - now.keys():
                print(name, "has no more ::", json.dumps(then[k]))
            print(f"{name}: {len(there)} lines, {len(held['lines'])} in the file")
    else:
        print(__doc__)


if __name__ == "__main__":
    main()
