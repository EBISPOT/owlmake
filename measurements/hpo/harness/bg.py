"""bg.py LOG CMD...: start CMD in a session of its own with the signals a shell ignores for a background command put back"""
import os, signal, sys
if os.fork(): os._exit(0)
os.setsid()
for s in (signal.SIGINT, signal.SIGQUIT, signal.SIGHUP): signal.signal(s, signal.SIG_DFL)
f = os.open(sys.argv[1], os.O_WRONLY | os.O_CREAT | os.O_TRUNC); os.dup2(f, 1); os.dup2(f, 2); os.dup2(os.open("/dev/null", 0), 0)
os.nice(10); os.execvp(sys.argv[2], sys.argv[2:])
