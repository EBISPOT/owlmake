# `$V` is `$(V)`, in a variable, a prerequisite, a function and a recipe. What follows the
# character is text, and `$$f` is the shell's.
V = one
W := $V.txt
F = src/$W src/two.txt

all: out.txt given.txt

out.txt: $F
	echo "[$V] [$Vx] [$W] [$(notdir $F)] [$q]" > $@
	for f in $F; do echo "$$f"; done >> $@

ifeq ($V,one)
given.txt: src/$W
	echo "$g and $g" > $@
endif
