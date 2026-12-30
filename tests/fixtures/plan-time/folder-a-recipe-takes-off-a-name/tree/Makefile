# A file goes by its name without the `./` it is written with, and what a run gives a variable
# is text. So `$(DIR)/` opens a name of `$^` for `DIR=other` and none for `DIR=./other`.
DIR ?= data

all: out.txt names.txt

out.txt: $(DIR)/a.txt
	cat $< > $@

names.txt: $(DIR)/a.txt $(DIR)/b.txt
	echo "$(patsubst $(DIR)/%,%,$^) $(<D) $(dir $<)" > $@
