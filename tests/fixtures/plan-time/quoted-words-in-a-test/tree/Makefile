# What a test compares, and the file it asks for, is what stands between the quotes of its words.
equal.txt:
	if [ "yes" = yes ]; then echo equal > $@; else echo differs > $@; fi

unequal.txt:
	if [ "yes" != 'yes' ]; then echo differs > $@; else echo equal > $@; fi

spelled.txt:
	if test "a"b = 'ab'; then echo equal > $@; else echo differs > $@; fi

joined.txt:
	if [ "a" = b ] || [ 'c  d' = "c  d" ]; then echo one > $@; else echo none > $@; fi

there.txt:
	if [ -f "there.in" ]; then echo there > $@; else echo missing > $@; fi

missing.txt:
	if [ ! -f 'late one.in' ]; then echo missing > $@; else echo there > $@; fi

holds.txt:
	if [ -s "empty.in" ]; then echo holds > $@; else echo empty > $@; fi

folder.txt:
	if [ -d "." ]; then echo folder > $@; else echo none > $@; fi

pattern.txt:
	if [ -f "*.in" ]; then echo named > $@; else echo none > $@; fi

escaped.txt:
	if [ a\ b = "a b" ]; then echo equal > $@; else echo differs > $@; fi
