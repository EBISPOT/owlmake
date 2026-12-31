# `--errors` keeps the rows a template cannot read in a file of their own, which another line
# of the recipe reads.
out.txt: terms.tsv
	robot template --prefix "X: http://x.org/" --template $< --force true --errors errors.tsv -o made.owl
	cut -f 2,3 errors.tsv > $@
	grep -c 'x.org/' made.owl >> $@
