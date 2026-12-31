#!/usr/bin/env python3
"""Build the Makefiles of `run_values.py` with GNU Make and with owlmake, and count the builds that differ.

    build_run_values.py run SET --om BINARY --into RESULTS.json [--every N] [--jobs N] [--make MAKE]
    build_run_values.py count RESULTS.json [BEFORE.json]
    build_run_values.py list RESULTS.json [WHAT] [N]
    build_run_values.py show SET CASE [RUN] --om BINARY [--plan]

`run_values.py` names the sets. Each run of a case is built three times: by GNU Make, by owlmake with the
Makefile there and no plan file, and by owlmake from the plan alone, written beforehand under nothing the run
gives. A run has the variables of its own in its environment and, of those of the caller, `PATH` alone. A
program called `robot` is owlmake's on every side.

A build is as make's (`same`) where the files that are left, with what is in them, and whether it exits with 0
are the same. Any other is called: `files`, where both exit with 0 and other files are left; `silent`, where
owlmake exits with 0 and make does not; `refused`, where make exits with 0 and owlmake stops before it writes
anything; `stops`, where it has written something; `no-plan`, where no plan could be written; `fails`, where
make fails and owlmake does; `crash`, where owlmake ends by a signal or a panic, or not within 30 seconds.

`--every N` builds each N-th Makefile of a set, the first among them. GNU Make's side is kept beside the
results (RESULTS.json.make) and used again.
"""
import collections
import hashlib
import json
import multiprocessing
import os
import shutil
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
import run_values as sets

CRASHED = (101, 124, 134, 139)
ONE_TIME = 1_700_000_000


def is_configuration(path):
    return path == "Makefile" or path.endswith("owlmake.yaml")


def lay_out(files):
    tree = tempfile.mkdtemp(dir=os.environ.get("BESIDE_MAKE_TMP"))
    for path, text in files.items():
        at = os.path.join(tree, path)
        os.makedirs(os.path.dirname(at), exist_ok=True)
        with open(at, "w") as f:
            f.write(text)
        os.utime(at, (ONE_TIME, ONE_TIME))
    return tree


def left(tree, files):
    """What a build wrote in `tree`, and None for each of `files` that it removed."""
    out = {}
    for folder, _, names in os.walk(tree):
        for name in names:
            path = os.path.relpath(os.path.join(folder, name), tree)
            if not is_configuration(path):
                with open(os.path.join(tree, path), errors="replace") as f:
                    text = f.read()
                if files.get(path) != text:
                    out[path] = text
    gone = (path for path in files if not is_configuration(path) and not os.path.exists(os.path.join(tree, path)))
    return out | dict.fromkeys(gone)


def call(command, tree, env, robot):
    env = {"PATH": robot + os.pathsep + os.environ["PATH"], "HOME": tree, "LANG": "C.UTF-8", **env}
    try:
        done = subprocess.run(command, cwd=tree, env=env, capture_output=True, stdin=subprocess.DEVNULL, text=True, errors="replace", timeout=30)
        return done.returncode, done.stderr
    except subprocess.TimeoutExpired:
        return 124, "not within 30 seconds"


def build(command, files, run, robot):
    tree = lay_out(files)
    try:
        status, said = call(command + run["args"], tree, run["env"], robot)
        return {"status": status, "files": left(tree, files), "said": said.strip()[-400:] if status else ""}
    finally:
        shutil.rmtree(tree, ignore_errors=True)


def plan_of(case, om, robot):
    """The plan file of a case, or None and what was said."""
    tree = lay_out(case["files"])
    try:
        _, said = call([om, "make", "--regenerate", "--plan-only"], tree, {}, robot)
        at = os.path.join(tree, "owlmake.yaml")
        return (open(at).read() if os.path.exists(at) else None), said.strip()[-400:]
    finally:
        shutil.rmtree(tree, ignore_errors=True)


def named(run):
    return " ".join(run["args"] + [f"env {k}={v}" for k, v in run["env"].items()]) or "-"


def key(case, run, make):
    return hashlib.sha1(json.dumps([case["files"], run, make], sort_keys=True).encode()).hexdigest()


def verdict(theirs, ours):
    last = ours["said"].splitlines()[-1][-240:] if ours["said"] else ""
    if ours["status"] in CRASHED or ours["status"] < 0:
        return ["crash", last]
    if theirs["status"]:
        return ["fails", last] if ours["status"] else ["silent"]
    if ours["status"]:
        return ["stops" if ours["files"] else "refused", last]
    a, b = theirs["files"], ours["files"]
    differ = sorted(k for k in a.keys() | b.keys() if a.get(k, 0) != b.get(k, 0))
    signs = ("-" if k not in b else "+" if k not in a else "~" for k in differ)
    return ["files", " ".join(s + k for s, k in zip(signs, differ))] if differ else ["same"]


def one_case(job):
    case, om, make, robot, known = job
    plan, why = plan_of(case, om, robot)
    alone = {path: text for path, text in case["files"].items() if path != "Makefile"}
    out, made = {}, {}
    for run in case["runs"]:
        k = key(case, run, make)
        theirs = made[k] = known.get(k) or build([make], case["files"], run, robot)
        at = f"{case['id']} | {named(run)}"
        out[f"{at} | with"] = verdict(theirs, build([om, "make"], case["files"], run, robot))
        if plan is None:
            out[f"{at} | alone"] = ["fails" if theirs["status"] else "no-plan", why[-240:]]
        else:
            out[f"{at} | alone"] = verdict(theirs, build([om, "make"], {**alone, "owlmake.yaml": plan}, run, robot))
    return out, made


def option(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


def count(out):
    n = collections.Counter(v[0] for v in out.values())
    print(f"{n.pop('same', 0)} of {len(out)} as make's;", ", ".join(f"{k} {n[k]}" for k in sorted(n)))


def beside(out, before):
    count(before)
    moves = collections.Counter((before[k][0], out[k][0]) for k in out.keys() & before.keys())
    for (was, is_now), n in sorted(moves.items()):
        if was != is_now:
            print(f"  {was} -> {is_now}: {n}")


def show(case, om, make, robot):
    print(case["files"]["Makefile"])
    want = sys.argv[4] if len(sys.argv) > 4 and not sys.argv[4].startswith("--") else None
    plan, why = plan_of(case, om, robot)
    alone = {path: text for path, text in case["files"].items() if path != "Makefile"}
    for run in case["runs"]:
        if want is None:
            print("run:", named(run))
        elif named(run) == want:
            print("make:", build([make], case["files"], run, robot))
            print("with:", build([om, "make"], case["files"], run, robot))
            print("alone:", build([om, "make"], {**alone, "owlmake.yaml": plan}, run, robot) if plan else why)
    if "--plan" in sys.argv:
        print(plan or why)


def main():
    what = sys.argv[1] if len(sys.argv) > 1 else "--help"
    if what in ("run", "show"):
        om, make = os.path.abspath(option("--om", "target/debug/om")), option("--make", "make")
        with tempfile.TemporaryDirectory() as robot:
            at = os.path.join(robot, "robot")
            with open(at, "w") as f:
                f.write(f'#!/bin/sh\nexec "{om}" "$@"\n')
            os.chmod(at, 0o755)
            cases = sets.cases(sys.argv[2])
            if what == "show":
                return show(next(c for c in cases if c["id"] == sys.argv[3]), om, make, robot)
            into = option("--into")
            known = json.load(open(into + ".make")) if os.path.exists(into + ".make") else {}
            of_case = lambda c: {k: known[k] for k in (key(c, run, make) for run in c["runs"]) if k in known}
            jobs = [(c, om, make, robot, of_case(c)) for c in cases[:: int(option("--every", "1"))]]
            out, made = {}, {}
            with multiprocessing.Pool(int(option("--jobs", "4"))) as pool:
                for o, m in pool.imap_unordered(one_case, jobs, chunksize=2):
                    out.update(o)
                    made.update(m)
        json.dump(dict(sorted(out.items())), open(into, "w"), indent=0)
        json.dump(made, open(into + ".make", "w"))
        count(out)
    elif what == "count":
        out = json.load(open(sys.argv[2]))
        count(out)
        if len(sys.argv) > 3:
            beside(out, json.load(open(sys.argv[3])))
    elif what == "list":
        out = json.load(open(sys.argv[2]))
        want, n = sys.argv[3] if len(sys.argv) > 3 else None, int(sys.argv[4]) if len(sys.argv) > 4 else 20
        for k in [k for k, v in out.items() if v[0] != "same" and want in (None, v[0])][:n]:
            print(k, "::", *out[k])
    else:
        print(__doc__)


if __name__ == "__main__":
    main()
