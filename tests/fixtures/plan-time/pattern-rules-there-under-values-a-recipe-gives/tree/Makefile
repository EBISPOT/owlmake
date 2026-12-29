# Which pattern rules there are, and which comes first, is decided by a value recipes give.
X = a

out.txt: src.txt
	$(MAKE) q.sub X=b
	$(MAKE) r.sub X=c
	cat q.sub r.sub > $@

ifeq ($(X),b)
%.sub: %.src
	echo "$(X) by its source: $$(cat $<)" > $@
endif

%.other: src.txt
	cat $< > $@

ifneq ($(X),a)
%.sub: src.txt
	echo "$(X), $* by any: $$(cat $<)" > $@
endif
