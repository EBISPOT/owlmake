# A rule needs a file named by a variable whose default stops the build: a run that names none
# builds nothing, whatever it asks for, and any other says which file it is.
X ?= $(error set X to the name of a table)

all: out.txt copied.txt

out.txt: $(X).tsv
	cat $< > $@
	echo "[$(X)] $(suffix $<)" >> $@

copied.txt: src.txt | $(X).tsv
	cat $< > $@

# A rule for a table a run may name.
made.tsv: src.txt
	echo "made of $$(cat $<)" > $@
