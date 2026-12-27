# The `echo` of the shell a recipe line runs in reads the backslashes of its text, where
# that shell is dash. The program `echo`, which make starts itself for a line with nothing
# in it for a shell, leaves them.
HEADER = "id\tlabel"
COLUMN = p\tq
NOTE ?= 1\t2

goal: table.txt line.txt said.txt

table.txt: in.txt
	echo $(HEADER) > $@
	echo 'x\ny' >> $@
	echo "one\ctwo" >> $@
	echo " and more" >> $@
	echo -n "no\tend" >> $@
	echo "$(shell cat in.txt) $(COLUMN) $(NOTE)" >> $@
	echo -e "a\tb" >> $@
	echo "\\t \0101 \x41 \q" a\\tb c\td >> $@
	if [ -f in.txt ]; then echo "in\tthere" >> $@; fi
	-true && echo "a\tlist" >> $@ || true
	false || echo "an\tanswer" >> $@

line.txt:
	echo last -n "a\\\\tb" > $@
	echo "names; robot \t x | curl y" >> $@

said.txt: in.txt
	$(MAKE) -s say > $@

say:
	@echo "\n** Report saved to: $@\n"
	@echo 'left \t as it is'
	@echo left \\t too
	@echo -e 'the \t program reads it'
	@echo '$(shell cat in.txt)'
	@echo "$(shell cat in.txt)"
	@echo 'a list \t of commands' && true
