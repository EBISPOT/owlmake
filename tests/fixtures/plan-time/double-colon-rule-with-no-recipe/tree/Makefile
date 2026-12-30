# A `::` rule with no recipe is given that of a pattern rule, as a target with one such rule is:
# the first that makes the name from the files there are. Each of the rules is out of date by what
# it needs, and by what the pattern rule needs.
all: x.txt y.txt w.txt g
x.txt:: a
x.txt:: b
	echo two $(W) $^ >> $@
y.txt:: a
y.txt:: b | c
w.txt:: b
	echo first >> $@
w.txt:: a
g:: a
g:: b
%.txt: %.in
	$(eval W := $(notdir $<))echo pattern $< $* >> $@
%.txt: %.mid
	echo from $< >> $@
%.mid: %.mid.src
	cp $< $@
