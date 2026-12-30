# The two halves give `V` one value but for the blank it ends with, which makes two names of
# `$(V).txt`: a run that gives `X=a V=1` needs `1.txt`, as one that gives neither does.
X ?= z
ifeq ($(X),a)
V = 1 # and a blank
else
V = 1
endif
all: out.txt $(V).txt
out.txt:
	echo "v=$(V)." > $@
1 .txt 1.txt:
	echo $@ > $@
