# A file that a line names stays, whichever listings the lines above it read under the
# values of the switches.
all: out.txt
MIR = true
PAT = true

ifeq ($(PAT),true)
read.txt: $(wildcard t/*.csv)
	cat $^ > $@
ifeq ($(MIR),true)
.PRECIOUS: t/m.csv
endif
endif

out.txt: $(patsubst %.tsv,%.owl,$(wildcard t/*.tsv))
	cat $^ > $@

t/%.owl: t/%.tsv
	cp $< $@

t/%.csv: t/%.owl
	cp $< $@
