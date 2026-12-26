# A `.IGNORE` that names no target is said of every one.
.IGNORE:

out.txt: made.x never.txt
	false
	echo made > $@

%.x:
	false
	echo $* > $@

never.txt:
	false && touch $@
