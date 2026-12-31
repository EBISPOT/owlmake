# A line that is not marked `override` leaves alone what one above it marked so gives.
override RECURSIVE = kept
RECURSIVE = lost
override SIMPLE := kept
SIMPLE := lost
override ADDED = kept
ADDED += lost
override DEFINED = kept
define DEFINED
lost
endef
override PRINTED = kept
PRINTED != echo lost
override TAKEN = kept
undefine TAKEN
TAKEN = lost
LIST = first
override LIST += kept
LIST = lost
override LIST += too
override INCLUDED = kept
include more.mk
override EXPORTED = kept
export EXPORTED = lost
override PARTS = a.part
PARTS += b.part
override MODE = plain
MODE = fast
# Below `override undefine` a line assigns the variable as ever.
override GONE = lost
override undefine GONE
GONE = first
GONE = kept
# One that has a value already is given no default, and is changed as ever.
GIVEN = first
override GIVEN ?= lost
GIVEN = kept

ifeq ($(MODE),fast)
half.txt:
	echo "the fast half" > $@
else
half.txt:
	echo "the plain half" > $@
endif

out.txt: half.txt own.txt $(PARTS)
	echo "[$(RECURSIVE)] [$(SIMPLE)] [$(ADDED)] [$(DEFINED)] [$(PRINTED)] [$(TAKEN)]" > $@
	echo "[$(LIST)] [$(INCLUDED)] [$(EXPORTED)] [$$EXPORTED] [$(GONE)] [$(GIVEN)]" >> $@
	cat $^ >> $@
	$(eval MODE = later)echo "$(MODE)" >> $@

# So do the lines of a target, of its own and of a pattern apart.
own.txt: override OWN = kept
own.txt: OWN = lost
own.txt: OWN += lost
own.txt: override OWN += too
own.txt: override BESIDE += alone
own.txt: BESIDE = lost
%.txt: override BY_PATTERN = kept
o%.txt: BY_PATTERN = lost
%.txt: override BY_BOTH = lost
own.txt: BY_BOTH = kept
BESIDE = none
own.txt:
	echo "[$(OWN)] [$(BESIDE)] [$(BY_PATTERN)] [$(BY_BOTH)]" > $@
%.part:
	echo "$*" > $@
