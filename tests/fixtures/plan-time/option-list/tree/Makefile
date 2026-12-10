NAMES = $(strip $(patsubst %.tsv, %, $(notdir $(wildcard data/*.tsv))))

out.txt:
	if [ "${NAMES}" ]; then printf "%s\n" --batch-patterns="$(NAMES)" > $@; fi
