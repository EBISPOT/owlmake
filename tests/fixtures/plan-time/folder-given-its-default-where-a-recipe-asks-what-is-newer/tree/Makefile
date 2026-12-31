# A run names the folder by its default, and the recipe asks which of the files it needs are
# newer.
DIR ?= data

out.txt: $(DIR)/a.txt a.txt b.txt
	echo "$?" > $@

%.txt: %.src
	cp $< $@
