X = true
Y = true

all: release qc

release: a.out
qc: b.out

# Each switch gives another target of the goal one more thing to make, whose rule
# is there whatever the switch says.
ifeq ($(X),true)
release: ax.out
endif
ifeq ($(Y),true)
qc: by.out
endif

a.out ax.out b.out by.out:
	echo $@ > $@

# A make that names no goal makes the first.
out.txt:
	$(MAKE)
	cat *.out > $@
