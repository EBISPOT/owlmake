#!/usr/bin/env python3
"""Compare GNU Make with om make (Makefile in the tree, and from the plan alone).

A case file holds cases separated by lines `=== name`; sections in a case:
  --- FILE [age=SECONDS]   contents of a file (Makefile among them)
  --- runs                 one run a line; `;;` parts commands run one after another in one
                           tree; words `env:NAME=V` go to the environment
"""
import os, re, shutil, subprocess, sys, tempfile, time, concurrent.futures as cf
OM = os.path.abspath(os.environ.get("OM", "target/fast/om"))
MAKE = os.environ.get("MAKE", "make")
VERB = "-v" in sys.argv
only = None
args = [a for a in sys.argv[1:] if a != "-v"]
if len(args) > 1: only = set(args[1:])
def parse(path):
    cases = []; cur = None; sec = None
    for line in open(path).read().split("\n"):
        m = re.match(r"^=== (\S+)", line)
        if m: cur = dict(name=m[1], files={}, ages={}, runs=[]); cases.append(cur); sec = None; continue
        m = re.match(r"^--- (\S+)(?: age=(\d+))?$", line)
        if m and cur is not None:
            sec = m[1]
            if sec != "runs": cur["files"][sec] = []; cur["ages"][sec] = int(m[2]) if m[2] else 1000
            continue
        if cur is None or sec is None: continue
        if sec == "runs":
            if line.strip(): cur["runs"].append(line)
        else: cur["files"][sec].append(line)
    for c in cases:
        for f, l in c["files"].items():
            while l and l[-1] == "": l.pop()
            c["files"][f] = "\n".join(l) + ("\n" if l else "")
    return cases
def lay(c, d, makefile=True):
    now = time.time()
    for f, text in c["files"].items():
        if (f == "Makefile" or f.endswith((".mk", ".Makefile"))) and not makefile: continue
        p = os.path.join(d, f); os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "w").write(text); os.utime(p, (now - c["ages"][f],) * 2)
def tree(d):
    out = {}
    for r, ds, fs in os.walk(d):
        ds[:] = [x for x in ds if x not in (".owlmake", ".robot", ".bin")]
        for f in fs:
            p = os.path.join(r, f); rel = os.path.relpath(p, d)
            if rel == "owlmake.yaml" or f == "Makefile" or f.endswith((".mk", ".Makefile")): continue
            out[rel] = open(p, "rb").read()
        for x in ds: out[os.path.relpath(os.path.join(r, x), d) + "/"] = b""
    return out
def run(tool, d, cmd):
    env = {k: v for k, v in os.environ.items() if k not in ("MAKEFLAGS", "MAKELEVEL", "MFLAGS")}
    words = cmd.split()
    for w in [w for w in words if w.startswith("env:")]:
        k, v = w[4:].split("=", 1); env[k] = v.replace("%20", " ")
    words = [w.replace("%20", " ") for w in words if not w.startswith("env:")]
    if tool[0] == MAKE:
        os.makedirs(d + "/.bin", exist_ok=True)
        open(d + "/.bin/robot", "w").write(f'#!/bin/sh\nexec {OM} "$@"\n'); os.chmod(d + "/.bin/robot", 0o755)
        env["PATH"] = d + "/.bin:" + env["PATH"]
    p = subprocess.run(tool + words, cwd=d, env=env, capture_output=True, text=True, timeout=120)
    return p.returncode, p.stdout, p.stderr
def one(c):
    out = []
    base = tempfile.mkdtemp(prefix="cmp-")
    try:
        plan = os.path.join(base, "plan"); os.makedirs(plan); lay(c, plan)
        rc, so, se = run([OM, "make", "--regenerate", "--plan-only"], plan, "")
        planned = rc == 0
        text = open(plan + "/owlmake.yaml").read() if planned and os.path.exists(plan + "/owlmake.yaml") else None
        if VERB: out.append(f"  plan rc={rc}\n" + (text if text else se))
        for r in c["runs"]:
            res = {}
            for which in ("make", "om", "alone"):
                d = os.path.join(base, f"{which}-{abs(hash(r))}"); os.makedirs(d)
                lay(c, d, which != "alone")
                if which == "alone":
                    if text is None: res[which] = ("REFUSED", se.strip().split("\n")[-1][:300]); continue
                    open(d + "/owlmake.yaml", "w").write(text)
                steps = []
                for cmd in r.split(";;"):
                    if cmd.strip().startswith("sh "):
                        time.sleep(0.05); subprocess.run(["sh", "-c", cmd.strip()[3:]], cwd=d); continue
                    if which == "make": rc, so, se2 = run([MAKE] + ([] if os.environ.get("NOS") else ["-s"]), d, cmd)
                    else: rc, so, se2 = run([OM, "make"], d, cmd)
                    lines = [l for l in so.split("\n") if l and not l.startswith("make")]
                    steps.append((0 if rc == 0 else 1, lines, tree(d), se2))
                res[which] = steps
            m = res["make"]
            for which in ("om", "alone"):
                o = res[which]
                if o[0] == "REFUSED": out.append(f"  {r!r} {which}: REFUSED {o[1]}"); continue
                bad = []
                for k, (a, b) in enumerate(zip(m, o)):
                    if a[0] != b[0]: bad.append(f"cmd{k}: exit make={a[0]} om={b[0]} :: {(b[3] if b[0] else a[3]).strip().split(chr(10))[-1][:300]}")
                    if a[2] != b[2]:
                        for f in sorted(set(a[2]) | set(b[2])):
                            if a[2].get(f) != b[2].get(f): bad.append(f"cmd{k}: {f}: make={a[2].get(f)!r} om={b[2].get(f)!r}"[:400])
                    if a[1] != b[1] and "-O" in os.environ.get("CMPFLAGS", "-O"): bad.append(f"cmd{k}: stdout make={a[1]} om={b[1]}"[:400])
                refused = any(b[0] and "error:" in b[3].lower() for b in o)
                out.append(f"  {r!r} {which}: " + ("ok" if not bad else "DIFF\n      " + "\n      ".join(bad)))
                if VERB and bad: out.append("    make err: " + m[-1][3][-300:])
    finally: shutil.rmtree(base, ignore_errors=True)
    return c["name"], out
cases = [c for c in parse(args[0]) if only is None or c["name"] in only]
with cf.ThreadPoolExecutor(int(os.environ.get("PAR","6"))) as ex:
    n = {"ok": 0, "DIFF": 0, "REFUSED": 0}
    for name, out in ex.map(one, cases):
        print("==", name)
        for l in out:
            print(l)
            for k in n: n[k] += len(re.findall(rf"(?:om|alone): {k}", l))
    print(n)
