# The line of the target is the same under either value of the switch, and what it gives is not.
IMP = true
ifeq ($(IMP),true)
V = data
else
V = more
endif

out.txt: OWN = its $(V)
out.txt:
	echo "[$(OWN)]" > $@
