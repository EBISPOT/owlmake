# The environment gives `V` the text it has by default in this half. The other half assigns it,
# with a blank at its end that decides which files are needed.
X ?= z
V ?= 0
ifneq ($(X),a)
V = 1 # one
endif
ifdef V
W = one
else
W = other
endif

out.txt: $(V).in
	echo "w=$(W)" > $@

0.in 1.in .in 1:
	echo $@ > $@
