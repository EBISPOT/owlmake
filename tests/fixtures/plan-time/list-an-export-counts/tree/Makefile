TSV =
out.txt: export HOW_MANY = $(words $^)
out.txt: $(TSV)
	echo "$^" > $@; sh say.sh >> $@
