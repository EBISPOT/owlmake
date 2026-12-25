# `touch` dates its files by the clock, or by what `-d`, `-t` or `-r` gives it, which is no
# file to touch. `find … -mtime +365` prints the files last changed over a year ago.
date.txt:
	touch -d 2020-01-01 date.tmp
	find date.tmp -mtime +365 > $@
stamp.txt:
	touch -t 202001020304 stamp.tmp
	find stamp.tmp -mtime +365 > $@
reference.txt:
	touch -d '2020-01-01 10:00' reference.tmp && touch -r reference.tmp like.tmp
	find like.tmp -mtime +365 > $@
now.txt:
	touch now.tmp
	find now.tmp -mtime +365 > $@
# With `-c` it makes no file.
not-made.txt:
	touch -c not-made.tmp
	echo done > $@
# The target itself, dated by a file.
itself.txt:
	touch -d 2020-01-01 itself.tmp
	echo made > $@
	touch -r itself.tmp $@
	find $@ -mtime +365 > itself.log
