# A run that gives the variable its value has no blank there.
LABEL = a b # said of every file
CHOSEN := $(if $(wildcard data/a.tsv),$(LABEL),none)

out.txt:
	echo "[$(CHOSEN)] [$(or $(wildcard data/b.tsv),$(LABEL))]" > $@
