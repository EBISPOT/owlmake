#!/usr/bin/env python3
"""Build small Makefiles with GNU Make and with owlmake, and count the builds that differ.

    beside_make.py run SET --om BINARY --into RESULTS.json [--jobs N] [--make MAKE] [--make-4.4.1 MAKE]
    beside_make.py count RESULTS.json [BEFORE.json]
    beside_make.py show SET CASE [RUN] --om BINARY [--plan]
    beside_make.py list RESULTS.json [WHAT] [N]

SET is a set of `needs_and_ways.py` (`needs_and_ways.py --list` names them). A set is a list of cases; a case is a
Makefile, the trees it is built in, and the command lines it is given. Each run of a case is
built three times: by GNU Make, by owlmake with the Makefile there and no plan file, and by
owlmake from the plan file alone, written beforehand under no value of the run's.

A build comes out as make's where the files that are left, with what is in them, and whether it
exits with 0 are the same. The recipes of a set note in `log.txt` what they did, so what ran, and
in which order, is among what is compared. What a build that does not come out as make's is
called: `silent`, where owlmake exits with 0 and make does not; `stops`, where make exits with 0
and owlmake does not; `refused`, where it does not and the message says that the plan holds one
value; `files`, where the exit status is the same and what is left is not.

A set of a build that follows ODK 1.7 is held to GNU Make 4.4.1 (`--make-4.4.1`), and any other
to 4.3 (`--make`, or the `make` there is). GNU Make's side is kept beside the results (RESULTS.json.make) and used again.
"""
import hashlib
import json
import multiprocessing
import os
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import needs_and_ways as sets

LEFT_OUT = {"Makefile", "owlmake.yaml"}


def lay_out(into, files, now, makefile=None):
    os.makedirs(into)
    for path, (content, age) in files.items():
        at = os.path.join(into, path)
        os.makedirs(os.path.dirname(at), exist_ok=True)
        if path.endswith("/"):
            continue
        with open(at, "w") as f:
            f.write(content)
        os.utime(at, (now - age, now - age))
    if makefile is not None:
        at = os.path.join(into, "Makefile")
        with open(at, "w") as f:
            f.write(makefile)
        os.utime(at, (now - 5000, now - 5000))


def left(tree):
    out = {}
    for folder, _, files in os.walk(tree):
        for name in files:
            at = os.path.join(folder, name)
            rel = os.path.relpath(at, tree)
            if rel in LEFT_OUT or name.endswith(".owlmake.yaml"):
                continue
            with open(at, errors="replace") as f:
                out[rel] = f.read()
    return out


def run(command, tree):
    env = {k: v for k, v in os.environ.items() if k not in ("MAKEFLAGS", "MFLAGS", "MAKELEVEL")}
    p = subprocess.run(command, cwd=tree, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, timeout=120)
    return p.returncode, p.stdout.decode(errors="replace")


def build(command, files, makefile, work, plan=None):
    tree = os.path.join(work, "tree")
    lay_out(tree, files, time.time(), makefile)
    if plan is not None:
        with open(os.path.join(tree, "owlmake.yaml"), "w") as f:
            f.write(plan)
    status, said = run(command, tree)
    files = left(tree)
    shutil.rmtree(tree)
    return {"ok": status == 0, "files": files, "said": said[-4000:]}


def runs(case):
    for state, files in case["states"].items():
        for args in case["runs"]:
            yield " ".join([state + ":"] + args), files, args


def key(case, name, make):
    said = json.dumps([case["makefile"], case["states"], name, make], sort_keys=True)
    return hashlib.sha1(said.encode()).hexdigest()


def one_case(job):
    case, om, make, known = job
    work = tempfile.mkdtemp(dir=os.environ.get("BESIDE_MAKE_TMP"))
    out, made = {}, {}
    try:
        planned = os.path.join(work, "planned")
        lay_out(planned, next(iter(case["states"].values())), time.time(), case["makefile"])
        status, said = run([om, "make", "--regenerate", "--plan-only"], planned)
        at = os.path.join(planned, "owlmake.yaml")
        plan = open(at).read() if status == 0 and os.path.exists(at) else None
        for name, files, args in runs(case):
            k = key(case, name, make)
            theirs = known.get(k) or build([make] + args, files, case["makefile"], work)
            made[k] = theirs
            for how in ("with", "alone"):
                if plan is None:
                    out[f"{case['id']} | {name} | {how}"] = ["refused", said[-300:]]
                    continue
                stands = how == "with"
                ours = build([om, "make"] + args, files, case["makefile"] if stands else None, work, None if stands else plan)
                out[f"{case['id']} | {name} | {how}"] = verdict(theirs, ours)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return out, made


def verdict(theirs, ours):
    if theirs["ok"] == ours["ok"] and theirs["files"] == ours["files"]:
        return ["same"]
    said = ours["said"].strip().splitlines()
    last = said[-1][-240:] if said else ""
    if theirs["ok"] and not ours["ok"]:
        refused = any(t in ours["said"] for t in ("a plan holds", "is written under", "cannot be given", "the plan is written", "plan states"))
        return ["refused" if refused else "stops", last]
    if ours["ok"] and not theirs["ok"]:
        return ["silent", last]
    a, b = theirs["files"], ours["files"]
    differ = sorted(k for k in a.keys() | b.keys() if a.get(k) != b.get(k))
    signs = ["-" if k not in b else "+" if k not in a else "~" for k in differ]
    return ["files", " ".join(s + k for s, k in zip(signs, differ))]


def option(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


def binary():
    return os.path.abspath(option("--om", "target/debug/om"))


def make_of(case):
    return option("--make-4.4.1") if case.get("make") == "4.4.1" else option("--make", "make")


def main():
    what = sys.argv[1] if len(sys.argv) > 1 else "--help"
    if what == "run":
        into = option("--into")
        kept = into + ".make"
        known = json.load(open(kept)) if os.path.exists(kept) else {}
        cases = sets.cases(sys.argv[2])
        jobs = [(c, binary(), make_of(c), {k: known[k] for name, _, _ in runs(c) if (k := key(c, name, make_of(c))) in known}) for c in cases]
        out, made = {}, {}
        with multiprocessing.Pool(int(option("--jobs", "4"))) as pool:
            for o, m in pool.imap_unordered(one_case, jobs, chunksize=2):
                out.update(o)
                made.update(m)
        json.dump(dict(sorted(out.items())), open(into, "w"), indent=0)
        json.dump(made, open(kept, "w"))
        count(out)
    elif what == "count":
        out = json.load(open(sys.argv[2]))
        count(out)
        if len(sys.argv) > 3:
            before = json.load(open(sys.argv[3]))
            both = out.keys() & before.keys()
            lost = sorted(k for k in both if before[k][0] == "same" and out[k][0] != "same")
            won = sorted(k for k in both if before[k][0] != "same" and out[k][0] == "same")
            print(f"before {sum(before[k][0] == 'same' for k in both)} of {len(both)} as make's; {len(won)} are so since, and {len(lost)} no longer")
            for k in lost[:20]:
                print("  lost:", k, out[k])
    elif what == "list":
        out = json.load(open(sys.argv[2]))
        want = sys.argv[3] if len(sys.argv) > 3 else None
        n = int(sys.argv[4]) if len(sys.argv) > 4 else 20
        for k in [k for k, v in out.items() if v[0] != "same" and (want is None or v[0] == want)][:n]:
            print(k, "::", *out[k])
    elif what == "show":
        case = next(c for c in sets.cases(sys.argv[2]) if c["id"] == sys.argv[3])
        print(case["makefile"])
        want = sys.argv[4] if len(sys.argv) > 4 and not sys.argv[4].startswith("--") else None
        if want is None:
            return
        make, om = make_of(case), binary()
        work = tempfile.mkdtemp()
        planned = os.path.join(work, "planned")
        lay_out(planned, next(iter(case["states"].values())), time.time(), case["makefile"])
        status, said = run([om, "make", "--regenerate", "--plan-only"], planned)
        plan = open(os.path.join(planned, "owlmake.yaml")).read() if status == 0 else print(said)
        for name, files, args in runs(case):
            if name != want:
                continue
            print("there:", {k: v[1] for k, v in files.items()})
            sides = [("make", build([make] + args, files, case["makefile"], work)),
                     ("with", build([om, "make"] + args, files, case["makefile"], work)),
                     ("alone", build([om, "make"] + args, files, None, work, plan))]
            for how, b in sides:
                print(f"--- {how}: ok={b['ok']} left={ {k: v for k, v in b['files'].items()} }\n{b['said'][-1500:]}")
        if "--plan" in sys.argv:
            print(plan)
        shutil.rmtree(work)
    else:
        print(__doc__)


def count(out):
    n = {}
    for v in out.values():
        n[v[0]] = n.get(v[0], 0) + 1
    print(f"{n.get('same', 0)} of {len(out)} as make's;", ", ".join(f"{k} {n[k]}" for k in sorted(n) if k != "same"))


if __name__ == "__main__":
    main()
