# The variable without which the build stops is the path of what is built from, and a function
# takes the name of the file out of it.
ifndef X
$(error X is unset)
endif

out.txt: $(notdir $(X)).tsv
	cat $< > $@
