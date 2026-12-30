# The program a line runs is what a command prints: the command runs when the line does, and
# no plan can ask for the program.
STARTS := $(shell head -1 which.txt)
FOLDER = $(shell echo .)

out.txt:
	`head -1 which.txt` backquotes > $@
	"`head -1 which.txt`" quoted >> $@
	$(shell head -1 which.txt) shell >> $@
	$(STARTS) assigned >> $@
	$(FOLDER)/one.sh folder >> $@
	`echo .`/one.sh part >> $@
	X=1 `head -1 which.txt` behind an assignment | cat >> $@
	echo said >> $@; `head -1 which.txt` second >> $@ && `echo echo` third >> $@
	false || `head -1 which.txt` answers >> $@
	-`head -1 which.txt` may fail >> $@
	if true; then `head -1 which.txt` inside >> $@; fi
