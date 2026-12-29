# A default a line gives a target says nothing where the variable has a value, and what the
# line says besides is then said of the variable itself.
HIDDEN = has
%.txt: private HIDDEN ?= x
out.txt:
	echo "[$(HIDDEN)]" > $@

# What the environment gives OWN counts for `a.log` and its default does not, so the
# pattern's line has the last word there.
%.log: OWN = pattern
a.log: OWN ?= target
a.log b.log:
	echo "[$(OWN)]" > $@

# No shell has SEEN in its environment but where a command line gives it.
%.env: SEEN ?= x
b%.env: SEEN := y
a.env bb.env:
	echo "[$(SEEN)][$$SEEN]" > $@

# An `export` alone defines a variable, so that no default below gives it a value.
export DECLARED
DECLARED ?= default
declared.txt: VALUE = $(DECLARED)
declared.txt:
	echo "[$(VALUE)]" > $@

# What a command line gives these is more than a plan says.
%.adds: ADDED += a
ou%.adds: override ADDED += b
out.adds:
	echo "[$(ADDED)]" > $@

%.keeps: override KEPT := a
out.keeps: KEPT += b
out.keeps:
	echo "[$(KEPT)]" > $@
