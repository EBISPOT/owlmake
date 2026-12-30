# `$(eval A += …)` adds to what the environment of a run gives the variable, or to its default.
# What a command line gives it stands as it is.
all: out.txt two.txt again.txt with.txt

out.txt: a.txt
	$(eval A += more)echo "$(A)" > $@

two.txt:: a.txt
	$(eval B += more)echo "$(B)" > $@
two.txt:: b.txt
	echo "$(B)" >> $@

again.txt: b.txt
	$(eval C += one)echo "$(C)" > $@
	$(eval C += two)echo "$(C)" >> $@

D ?= own
with.txt: b.txt
	$(eval D += more)echo "$(D)" > $@
