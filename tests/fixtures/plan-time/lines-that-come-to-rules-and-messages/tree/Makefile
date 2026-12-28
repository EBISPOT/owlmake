all: out.txt named.txt own.txt kept.txt told.txt

NEEDS = out.txt: first.txt second.txt
$(NEEDS)
out.txt:
	cat $^ > $@

first.txt second.txt:
	echo $@ > $@

# The recipe stands below the line, behind a `;` of it, and in the variable.
NAMED = named.txt: first.txt
$(NAMED)
	cat $< $< > $@

OWN = own.txt: second.txt
$(OWN) ; cat $< $< > $@

KEPT = kept.txt: first.txt ; cat $$< $$< $$< > $$@
$(KEPT)

SAID = told.txt: WORD = own words
$(SAID)
told.txt:
	echo "$(WORD)" > $@

# Each of these comes to nothing.
HELLO = $(warning hello)
$(HELLO)
$(warning building $(NAMED) with $(UNSET))
$(if $(UNSET),,$(warning UNSET is unset))
$(EXTRA)

# What follows an `endif` or an `else` says nothing, and neither does a line of the half
# that is not taken.
ifeq (a,b)
no line of a build
ifeq a b
endif no more
else the other half
NEEDS =
endif of this
