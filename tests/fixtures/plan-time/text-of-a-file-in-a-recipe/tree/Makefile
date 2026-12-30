# `$(file <NAME)` in a recipe is the text of the file as the recipe starts: what the target
# needs is made by then. The newline it ends with is no part of it, and a file that is not
# there has none. A file read as an assignment is made is read as the build starts. A function
# may take the words of one with several lines.
FIRST := $(file <line.txt)
BOTH = $(file < made.txt)

out.txt: made.txt
	echo "$(FIRST)" > $@
	echo "[$(file <not-there.txt)] [$(strip $(file <line.txt))]" >> $@
	echo $(foreach word,$(BOTH),-x $(word)) >> $@
	printf '%s\n' $(addprefix of-,$(BOTH)) >> $@

made.txt: lines.txt
	sed 's/^/made of /' $< > $@
