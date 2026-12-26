# Under prepare_release and under the default goal too, what stands before a target of
# the release among the needs of another is made first, though the goal lists both.
ASSETS = art.owl x.owl y.owl

.PHONY: all prepare_release checks assets
all: $(ASSETS)

# The files and checks of the groups it opens are made where they stand.
prepare_release: checks
	echo released >> order.log
checks: x.owl check-x assets
assets: y.owl check-y art.owl
.PHONY: check-x check-y
check-x check-y:
	echo $@ >> order.log

art.owl: first.txt y.owl x.owl
	echo $@ >> order.log
	cat first.txt y.owl x.owl > $@

first.txt:
	echo $@ >> order.log
	test ! -f fails.txt
	cp a.txt $@

x.owl y.owl: a.txt
	echo $@ >> order.log
	cp a.txt $@

# The third time first.txt fails, so nothing after it is made.
out.txt: a.txt
	$(MAKE)
	cp order.log bare.log
	rm -f art.owl x.owl y.owl first.txt
	$(MAKE) prepare_release
	rm -f art.owl x.owl y.owl first.txt
	cp a.txt fails.txt
	-$(MAKE)
	cp a.txt $@
