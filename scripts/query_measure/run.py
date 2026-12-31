#!/usr/bin/env python3
"""run.py LIMIT_MB TIMEOUT_S CMD... : run a command in its own process group, print
seconds, peak MiB, exit (or OOM / TIME) on one line."""
import os, sys, time, signal, subprocess
lim, tmo, cmd = float(sys.argv[1]), float(sys.argv[2]), sys.argv[3:]
t = time.time()
p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE if False else open(os.environ.get('ERR', '/dev/null'), 'w'), start_new_session=True)
peak, why = 0.0, None
def rss():
    try:
        for l in open(f'/proc/{p.pid}/status'):
            if l.startswith('VmHWM'): return int(l.split()[1]) / 1024
    except OSError: pass
    return 0
while True:
    r = p.poll()
    if r is not None: break
    m = rss(); peak = max(peak, m)
    if m > lim: why = 'OOM'
    if time.time() - t > tmo: why = why or 'TIME'
    if why:
        os.killpg(p.pid, signal.SIGKILL); p.wait(); r = why; break
    time.sleep(0.02)
import resource
if not why: peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1024
print(f'{time.time()-t:.1f}\t{peak:.0f}\t{r}', flush=True)
