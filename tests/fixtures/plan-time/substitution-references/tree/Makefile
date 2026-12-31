# `$(NAME:FROM=TO)` is each word of NAME's value with the FROM it ends in made into TO,
# and with a `%` in FROM what `patsubst` gives: in a prerequisite, the name of a target,
# a recipe, and of a variable, an automatic variable and the files a pattern names.
SOURCES = src/one.in src/two.in src/three.other
NAME = SOURCES
EXT = in
TABLES := $(wildcard tables/*.tsv)
WHO ?= ann.x

all: $(SOURCES:.in=.out) tables.txt words.txt

$(SOURCES:.in=.out):
	echo "$@ from $(@:.out=.in) in $(@D:src=source), $(@F:.out=)" > $@

tables/%.made: tables/%.tsv
	echo "$(<:.tsv=.was) for $(@:tables/%=%)" > $@

tables.txt: $(TABLES:.tsv=.made)
	cat $^ > $@
	echo "$(^:tables/%.made=-i %)" >> $@

words.txt: src/one.in src/two.in
	echo "[$(SOURCES:.in=)] [$(SOURCES:=.bak)] [$(SOURCES:src/one.in=x)]" > $@
	echo "[$(SOURCES:src/%.in=%/%)] [$(SOURCES:.in=%)] [$(SOURCES:.in=a,b)] [$(SOURCES:.in= .c)]" >> $@
	echo "[$($(NAME):.$(EXT)=.o)] [${SOURCES:.in=.d}] [$(^:.in=.e)] [$(<:.in=.f)]" >> $@
	echo "[$(SOURCES:.in)] [$(NONE:=.g)] [$(foreach f,$(SOURCES:.in=.h),<$(f)>)]" >> $@
	echo "[$(WHO:.x=.y)] [$(patsubst src/two.in,b%,$(SOURCES))] [$(patsubst %.in,%-%,$(SOURCES))]" >> $@
