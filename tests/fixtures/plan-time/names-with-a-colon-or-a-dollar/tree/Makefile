# In a rule, `\:` is a colon of a name and `$$` a dollar of it. A target with a colon in its
# name writes a line of `log.txt` and no file of its own, since not every system can hold one.
NAMED = c\:d.txt
LIST = one.txt two.txt
V = all

out.txt: a\:b.txt b$$x.txt $(NAMED) f\:one.txt f\:two.txt s$$one.txt p$$q.up | o\:o$$.txt
	echo '$^ and $|' > $@
	cat 'b$$x.txt' 's$$one.txt' 'p$$q.up' log.txt >> $@

a\:b.txt: V = own
a\:b.txt $(NAMED) o\:o$$.txt:
	echo '$@ $(V)' >> log.txt

b$$x.txt one.txt two.txt:
	echo '$@ $(V)' > '$@'

f\:one.txt f\:two.txt: f\:%.txt: %.txt
	echo '$@ $* $<' >> log.txt

s$$%.txt: %.txt
	echo '$@ $* $<' > '$@'

%.up: %.low
	echo '$@ $* $<' > '$@'

# Only below this line is what a rule needs expanded again.
.SECONDEXPANSION:
again.txt: $$(LIST) b$$$$x.txt
	echo '$^' > $@
