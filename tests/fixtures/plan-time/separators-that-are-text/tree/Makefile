# A `;`, an `&&`, an `||` or a `|` behind a backslash or in quotes is text, a quote behind
# a backslash closes none. A `;` in a group or a loop inside an `if` ends no part of the
# `if`.

goal: escaped.txt quoted.txt branch.txt

escaped.txt: in.txt
	find . -name in.txt -exec cat {} \; > $@
	echo a\; b \&\& c \|\| d \| e >> $@
	echo it\'s\; >> $@; echo 'a\' >> $@; echo 'b; c' >> $@
	cp in.txt a\;b.tmp && mv a\;b.tmp left.tmp && cat left.tmp >> $@

quoted.txt: in.txt
	echo "a \"b; c\" d" > $@; echo "e \"f && g\"" >> $@
	sed "s/one/a \"b | c; d\"/" in.txt >> $@
	echo "$$(echo "a; b")" "$${NONE:-c; d}" >> $@
	awk "BEGIN { print \"a; b\" }" | cat >> $@
	false || printf '%s\n' "a \"b || c\"" >> $@

branch.txt: in.txt
	if [ -f in.txt ]; then echo "a \"b; c\"" > $@; else echo no > $@; fi
	if [ -f in.txt ]; then for i in $$(cat in.txt); do echo "$$i;"; done >> $@; fi
	if [ -f in.txt ]; then (echo a; echo b) >> $@; { echo c; echo d; } >> $@; fi
	if [ -f in.txt ]; then echo $$(echo a; echo b) >> $@; fi
	if [ -f in\.txt ]; then echo yes >> $@; else echo no >> $@; fi
	if [ a\;b = "a;b" ]; then echo yes >> $@; else echo no >> $@; fi
