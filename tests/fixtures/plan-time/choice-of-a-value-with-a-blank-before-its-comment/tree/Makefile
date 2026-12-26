# The blank ahead of the comment is part of the value, in the text a choice takes too.
LABEL = a b # said of every file
CHOSEN := $(if $(wildcard data/a.tsv),$(LABEL),none)

out.txt:
	echo "[$(CHOSEN)] [$(or $(wildcard data/b.tsv),$(LABEL))]" > $@
