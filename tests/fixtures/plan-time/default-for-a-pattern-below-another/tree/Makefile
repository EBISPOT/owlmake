# A line for the names of one pattern that gives a variable by default (`?=`) gives nothing
# where a line for another pattern has given it. A target's own line gives it whatever they do.
GLOBAL = built
all: out.txt

%.txt: MODE = own
o%.txt: MODE ?= later
o%.txt: WHO ?= first
ou%.txt: WHO ?= second
%.txt: NONE =
o%.txt: NONE ?= some
%.txt: GLOBAL ?= mine
%.txt: ONCE := now
o%.txt: ONCE ?= later
%.txt: export SEEN ?= told
o%.txt: SEEN ?= later
out.txt: OF ?= itself
%.txt: OF = pattern
ou%.txt: LAST = later
o%.txt: LAST ?= first

out.txt other.txt plain.txt: src/one.txt
	echo "$(MODE) $(WHO) [$(NONE)] $(GLOBAL) $(ONCE) $(SEEN) [$$SEEN] $(OF) $(LAST)" > $@
