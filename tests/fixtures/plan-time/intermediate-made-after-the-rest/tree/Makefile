# What only a pattern rule names is made after the rest of what a target needs, whether the
# target is there or not, and not at all where one of the rest fails. The files it is made
# from are made where it stands.
out.txt: src.txt
	$(MAKE) absent-a.txt
	$(MAKE) there-a.txt
	-$(MAKE) fails-a.txt
	$(MAKE) two-steps-a.txt
	$(MAKE) -B absent-a.txt
	cp src.txt $@

absent-%.txt: %.mid first.txt second.txt
	echo $@ >> order.log
	cat $^ > $@

there-%.txt: %.mid first.txt second.txt
	echo $@ >> order.log
	cat $^ > $@

# a.other is not made.
fails-%.txt: %.other first.txt no.txt
	cat $^ > $@

two-steps-%.txt: %.last first.txt %.raw
	echo $@ >> order.log
	cat $^ > $@

.PRECIOUS: %.mid %.other %.last
%.mid %.other: %.raw
	echo $@ >> order.log
	cp $< $@

%.last: %.nearly
	echo $@ >> order.log
	cp $< $@

%.nearly: %.raw
	echo $@ >> order.log
	cp $< $@

%.raw: src.txt
	echo $@ >> order.log
	cp $< $@

first.txt second.txt: src.txt
	echo $@ >> order.log
	cp $< $@

no.txt:
	test -f nowhere
