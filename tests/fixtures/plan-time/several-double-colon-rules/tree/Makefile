.PHONY: age test

# The files as an earlier build left them.
age:
	touch -d '2024-01-01 00:00' old.in other.in
	echo logged > log.txt
	touch -d '2024-01-02 00:00' log.txt
	touch -d '2024-01-03 00:00' new.in

out.txt: log.txt made.txt always.txt listed.txt x.part y.part own.txt test
	cat log.txt made.txt always.txt listed.txt x.part y.part own.txt test.log > $@

# Each is run where something it needs itself is newer than the file was before any
# of them ran: not the first, and the third too, though the second has just written
# the file.
log.txt:: old.in
	echo "first $< $^ $?" >> $@
log.txt:: old.in new.in
	echo "second $< $^ $?" >> $@
log.txt:: other.in new.in | dir
	echo "third $< $^ $? $|" >> $@
dir:
	mkdir $@

# What the second needs is made once the first has run, and reads what that wrote.
made.txt:: one.mid
	cat $^ >> $@
	echo told > told.txt
made.txt:: two.mid
	cat $^ >> $@
one.mid: old.in
	cp $< $@
two.mid:
	cat told.txt > $@

# One that needs nothing is run each time, and one with no recipe says only what is
# made before those after it.
always.txt:: first.mid
always.txt:: old.in
	cat first.mid $< >> $@
always.txt::
	echo "each time" >> $@
first.mid:
	echo first > $@

# Each of the files a pattern names is needed by one of the rules.
listed.txt:: $(wildcard parts/*.in)
	cat $^ >> $@
listed.txt:: $(wildcard none/*.in) old.in
	echo "opens $<" >> $@

# `$*` is each rule's own.
x.part y.part:: %.part: parts/%.in
	echo "$* from $<" >> $@
x.part:: x.%: old.in
	echo "$* too, from $<" >> $@

# A variable given to the target is given to each of its rules, and what a recipe has
# in its environment or takes from a command is made for each.
own.txt: export AT = $@ from $<
own.txt:: V = own
own.txt:: old.in
	echo "$(V) $$AT $(shell cat old.in)" >> $@
own.txt:: other.in
	echo "$(V) $$AT $(shell cat other.in)" >> $@

# A phony target takes each in turn, and a run that gives the switch has one more.
test:: test-one
	echo one >> test.log
test:: test-two
	echo two >> test.log
test-one test-two:
	echo $@ >> test.log
ifeq ($(MORE),true)
test:: test-three
	echo three >> test.log
test-three:
	echo $@ >> test.log
endif
