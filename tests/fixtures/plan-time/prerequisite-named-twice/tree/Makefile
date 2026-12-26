# A name given twice among a target's prerequisites: `$^` has it once, at its first
# place, and `$+` as often as it is given.
all: out.txt parts.txt a.pair b.pair joined.txt listed.txt named.txt

out.txt: src.d/a.in src.d/b.in src.d/a.in src.d/c.in src.d/b.in
	echo "[$^] [$+] [$<] $(words $^) $(words $+)" > $@
	cat $^ >> $@

parts.txt: src.d/a.in ./src.d/a.in | src.d/a.in src.d/b.in src.d/b.in
	echo "[$(^F)] [$(+F)] [$|]" > $@

# For `a` the two prerequisites are one file.
%.pair: src.d/a.in src.d/%.in
	echo "[$^] [$+]" > $@

# Two rules of one target give a name each: the recipe's own names lead.
joined.txt: src.d/a.in src.d/b.in
joined.txt: src.d/b.in src.d/c.in
	echo "[$^] [$+] [$<]" > $@

# The files a pattern names, one of them given by itself before.
listed.txt: src.d/b.in $(wildcard src.d/*.in)
	echo "[$^] [$+]" > $@

# The extension of a name is one of the file's own name, never of its folder's.
named.txt: src.d/a.in
	echo "$(basename ./src.d/one src.d/two.txt src.d/a.b/three ../four .d five.x.y)" > $@
