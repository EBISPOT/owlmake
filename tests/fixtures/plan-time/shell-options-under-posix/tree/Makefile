.POSIX:

out.txt: in.txt
	-grep -q nothing $<; echo past a command >> $@
	echo "$(.SHELLFLAGS)" >> $@
	cat $< >> $@
