# The recipe of the target asked for does not read X, whose default stops what reads it.
X ?= $(error set X)

all: out.txt x.txt

out.txt:
	echo built > $@

x.txt:
	echo "$(X)" > $@
