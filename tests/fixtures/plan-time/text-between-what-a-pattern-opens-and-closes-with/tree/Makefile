TABLES := $(wildcard tables/hp-*.babelon.tsv)
LANGUAGES := $(patsubst tables/hp-%.babelon.tsv, %, $(TABLES))

out.txt: $(foreach l,$(LANGUAGES),made/$(l).txt)
	echo $(LANGUAGES) > $@
	echo "[$(TABLES:tables/hp-%.babelon.tsv=%)], $(words $(LANGUAGES)) of them" >> $@
	echo "$(foreach l,$(LANGUAGES),<$(l)>)" >> $@
	cat $^ >> $@

made/%.txt: tables/hp-%.babelon.tsv
	mkdir -p made
	echo "made of $<" > $@
