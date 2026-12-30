# The two halves give `V` the same value, which ends with a blank, and a run that names it
# without one needs another file.
X ?= z
ifeq ($(X),a)
V ?= 1 # one
else
V = 1 # one
endif

all: out.txt $(V).txt

out.txt:
	echo out > $@

1 .txt 1.txt:
	echo $@ > $@
