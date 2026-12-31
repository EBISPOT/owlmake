# What a second expansion reads is one word, with the blanks in it.
.SECONDEXPANSION:
NAMES = one two
all: out.txt one.made two.made one.fixed listed.txt

out.txt: src/one.in $$(patsubst %,src/%.txt,$$(NAMES) one) | $${ORDER}
	echo "[$^] [$+] [$|]" > $@
ORDER = src/one.in $(addprefix src/, two.in)

%.made: src/%.txt $$(addsuffix .in, src/$$* src/two)
	cat $^ > $@

# Each `%` of a static pattern rule is the text, in a function too.
one.fixed: %.fixed: src/%.txt $$(patsubst %,src/%.in, one)
	echo "[$^]" > $@

listed.txt: $$(wildcard src/*.txt) | src/one.in
	echo "[$^] [$|]" > $@
