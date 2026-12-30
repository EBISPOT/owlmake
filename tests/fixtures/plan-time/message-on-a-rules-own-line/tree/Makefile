# Messages on the line of a rule: among its targets, among what it needs, and in the value
# of a variable that it or a line alone reads. Each is printed as the build starts, with what
# the run gives.
WHO ?= you
A = $(info a file for $(WHO))a.txt
HELLO = $(info hello $(WHO))
$(HELLO)
$(info ahead)out.txt: $(info of $(WHO)) $(A) ; cat $< > $@
$(info of two) b.txt c.txt: a.txt
	cat $< > $@
%.x: a.txt $(info of a pattern)
	cat $< > $@
all: out.txt b.txt
