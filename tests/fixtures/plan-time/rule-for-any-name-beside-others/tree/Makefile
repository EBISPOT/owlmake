.PHONY: all
all: out.txt kinds.txt

include site.mk

# A variable of its own goes to all it needs, and to what that is made from.
out.txt: V = own
out.txt: tool lib/tool z.foo notes.txt
	cat $^ > $@
	echo $(V) $(SITE) >> $@

# What a pattern rule needs is made by no rule for any name.
%.foo: %.bar
	cat $< > $@

# A name of a kind the build knows is made by none either: `.sh` is a suffix every
# build knows, `.kept` is one the lines below add, and `%.log` has a rule that says no more.
.SUFFIXES: .kept
%.log:

%: %.gen
	cat $< > $@
	echo any name >> $@

kinds.txt:
	for name in a.sh a.kept a.log a.any y.foo; do \
	  if make $$name > /dev/null 2>&1; then echo "$$name is made"; else echo "$$name is not"; fi; \
	done > $@
