out.txt: $(if $(wildcard data/a.tsv),data/a.tsv,data/b.tsv)
	cat $^ > $@
