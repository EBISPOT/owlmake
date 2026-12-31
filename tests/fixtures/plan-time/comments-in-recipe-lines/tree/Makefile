# In a recipe line a `#` that opens a word starts a comment, and the shell reads
# nothing of the rest of the line.

NOTED = noted \# by its value
QUOTED = quoted \# `touch commented-8.txt`

after-a-command.txt:
	echo one > $@ # && echo two > commented-1.txt
	echo three >> $@ #glued
	echo four >> $@;# after an operator

# A comment holds no quotes, no commands and no names of files.
of-any-text.txt:
	echo one > $@ # don't `touch commented-2.txt` $$(touch commented-3.txt) | tee commented-4.txt

moved.txt:
	echo one > moved.tmp
	cp moved.tmp $@ # && mv moved.tmp commented-5.txt

after-a-list.txt:
	false || true # it may fail
	false || echo one > $@ # it did

# The value of a variable is part of the line the shell reads.
in-a-value.txt:
	echo $(NOTED) > commented-6.txt
	echo $(strip $(NOTED)) > commented-7.txt
	echo $(strip $(QUOTED)) && echo two > commented-9.txt
	echo one > $@

# Anywhere else a `#` is a character of its word.
in-a-word.txt:
	echo a#b '# c' "# d" \# e > $@
	echo "$(NOTED)" >> $@
	set -- 1 2; echo $$# >> $@

whole-line.txt:
	# one
	@# two
	echo three > $@

# A comment ends with its line, a backslash at the end of it included: the next line
# is a command of its own.
continued.txt:
	echo one > $@ # and then \
	echo two >> $@

continued-whole-line.txt:
	# first \
	echo one > $@
	@# then \
	echo two >> $@

continued-list.txt:
	echo one > list-one.txt && # and then \
	echo two > $@

continued-loop.txt:
	for i in 1 2; do \
		# each of them \
		echo $$i >> $@; \
	done # both

continued-case.txt:
	case $@ in # which \
		*.txt) # this one \
			echo text > $@ ;; \
		*) echo other > $@ ;; \
	esac

continued-test.txt:
	if [ -f in.txt ]; then # it is there \
		echo yes > $@; # so \
	else \
		echo no > $@; \
	fi # either way
