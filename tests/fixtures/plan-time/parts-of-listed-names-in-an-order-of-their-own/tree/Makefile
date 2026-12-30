TABLES := $(wildcard tables/hp-*.tsv)

out.txt: $(sort $(TABLES))
	echo $(sort $(patsubst tables/hp-%.tsv,%,$(TABLES))) > $@
	echo $(sort $(patsubst tables/%.tsv,%,$(TABLES))) >> $@
	cat $^ >> $@
