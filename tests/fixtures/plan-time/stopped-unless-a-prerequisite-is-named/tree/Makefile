# The variable without which the build stops is the name of what is built from.
ifndef X
$(error X is unset)
endif

out.txt: $(X).tsv
	cat $< > $@
