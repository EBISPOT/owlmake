# A variable a line gives one target may have any name, one made of other variables
# among them, and may be given what a command prints.
N = NAME
U = the build's

out.txt: named.txt part.txt slash.txt words.txt printed.txt added.txt pattern.gen given.txt exported.txt plain.txt colons.txt
	cat $^ > $@

named.txt: $(N) = its own
named.txt: ${N} += and more
named.txt:
	echo "$(NAME)" > $@

part.txt: P = A
part.txt: $(P)_$(N) := of its own $(P)
part.txt:
	echo "$(A_NAME)" > $@

slash.txt: a/b = one with a slash
slash.txt: a*b,c ?= others
slash.txt:
	echo "$(a/b), $(a*b,c)" > $@

# A word that says how a variable is given is a name where the operator follows it.
words.txt: export = as a name
words.txt: private private = of another
words.txt:
	echo "$(export), $(private)" > $@

# A command is run once, when the build starts, in either spelling.
printed.txt: U != cat data.txt; echo ")" >> runs.txt
printed.txt:
	echo "$(U)" > $@
	echo "$(U)" >> $@
added.txt: U!=cat data.txt
added.txt: U += and $(LATER)
LATER = later
added.txt:
	echo "$(U)" > $@
%.gen: U != sed s/data/pattern/ data.txt
pattern.gen:
	echo "$(U)" > $@
given.txt: export U != cat data.txt
given.txt:
	echo "$$U" > $@

# An `export` that names one says it of the value a target is given.
export OWN
exported.txt: OWN = its own
exported.txt:
	echo "[$$OWN]" > $@
plain.txt:
	echo "[$$OWN] $(U) $(NAME)" > $@

# A rule with two colons gives one as a rule with one does.
colons.txt:: U = two; colons
colons.txt::
	echo "$(U)" > $@
