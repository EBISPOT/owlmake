# A rule for any name with two colons is used beside the rules for some names, where what
# it needs is there, and makes what another pattern rule needs. One with one colon is not.
all: a.txt b.txt c.txt d.out

%:: %.gen
	echo "$@ of $<" > $@

%.txt: %.src
	echo "$@ of $<" > $@

%.out: %.mid
	cat $< > $@
