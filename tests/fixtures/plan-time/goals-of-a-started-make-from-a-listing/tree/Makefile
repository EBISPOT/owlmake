TABLES := $(wildcard tables/hp-*.babelon.tsv)
LANGUAGES := $(patsubst tables/hp-%.babelon.tsv, %, $(TABLES))
RUN = ""

out.txt:
	$(MAKE) $(foreach l, $(LANGUAGES), check-$(l))
	$(MAKE) all-tables RUN="-n 1"
	cat checked.txt > $@

all-tables:
	$(MAKE) $(foreach l, $(LANGUAGES), check-$(l))

check-%: tables/hp-%.babelon.tsv
	echo "checked $* with $(RUN)" >> checked.txt
