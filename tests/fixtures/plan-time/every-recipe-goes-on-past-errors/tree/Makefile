# A `.IGNORE` that names no target is said of every one, and of the makes the recipes
# start, which make hands it to as `-i`.
.IGNORE:

goal: out.txt told.txt

out.txt: made.x never.txt
	false
	echo made > $@

%.x:
	false
	echo $* > $@

never.txt:
	false && touch $@

told.txt:
	echo "$$MAKEFLAGS" | tr -d -c 'ikB\n' > $@
