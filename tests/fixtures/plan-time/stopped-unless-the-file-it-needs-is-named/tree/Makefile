# The variable without which the build stops is the name of what is built from, a file of the
# repository or one a rule makes.
ifndef X
$(error X is unset)
endif

all.txt: $(X).tsv
	cat $< > $@

out.txt:
	$(MAKE) all.txt X=a
	mv all.txt first.txt
	$(MAKE) all.txt X=made
	cat first.txt all.txt > $@

made.tsv: src.txt
	sed s/src/made/ $< > $@
