# Without -k nothing is made after a target that failed: not the goals that come after
# it, and not what else a target that needs it needs. With -k all of that is made.
out.txt: a.txt
	-$(MAKE) failing.txt goal.txt
	-$(MAKE) -k failing.txt goal-kept.txt
	-$(MAKE) earlier.txt failing.txt
	-$(MAKE) checks
	-$(MAKE) -k checks-kept
	-$(MAKE) needing.txt
	-$(MAKE) -k needing-kept.txt
	-$(MAKE) checks-parted last.txt
	-$(MAKE) -k needing-both.txt
	cp a.txt $@

failing.txt failing-check:
	test -f nowhere

goal.txt goal-kept.txt earlier.txt last.txt: a.txt
	cp $< $@

.PHONY: failing-check checks checks-kept checks-parted
checks: check-before failing-check check-after
checks-kept: failing-check check-kept
checks-parted: failing-check

.PHONY: check-before check-after check-kept
check-before check-after check-kept:
	cp a.txt $@.made

needing.txt: failing.txt beside.txt
	cp a.txt $@

needing-kept.txt: failing.txt beside-kept.txt
	cp a.txt $@

beside.txt beside-kept.txt: a.txt
	cp $< $@

# What failed is failed for a target made after it that needs it too.
needing-both.txt: failing.txt needing-one.txt beside-both.txt
	cp a.txt $@

needing-one.txt: a.txt failing.txt
	cp a.txt $@

beside-both.txt: a.txt
	cp $< $@
