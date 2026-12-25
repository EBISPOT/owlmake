# `x.out`, `e.out`, `y.out`, `w.out` and `late.out` have rules of their own that
# hold the pattern rule's recipe. The file each is made from is not there, and
# neither is `p.in`, so there is no rule for `p.out`, which stands. The others
# cannot be made, but `late.out`, whose file comes once the plan is written.
BRI = false

out.txt:
	$(MAKE) p.out; echo "p.out: $$?" > $@
	$(MAKE) x.out; echo "x.out: $$?" >> $@
	$(MAKE) absent.out; echo "absent.out: $$?" >> $@
	$(MAKE) e.out; echo "e.out: $$?" >> $@
	$(MAKE) x.end; echo "x.end: $$?" >> $@
	$(MAKE) y.out; echo "y.out: $$?" >> $@
	$(MAKE) y.out BRI=true; echo "y.out BRI=true: $$?" >> $@
	$(MAKE) w.res; echo "w.res: $$?" >> $@
	$(MAKE) late.out; echo "late.out: $$?" >> $@
	$(MAKE) sub/o-x; echo "sub/o-x: $$?" >> $@
	$(MAKE) sub/o-z; echo "sub/o-z: $$?" >> $@

%.out: %.in
	cp $< $@

x.out: x.in
	cp $< $@

absent.out: absent.in
	cp $< $@

e.out: e.in extra.txt
	cp $< $@

late.out: late.in
	cp $< $@

%.end: %.out
	cp $< $@

ifeq ($(BRI),true)
y.out: y.in
	cp $< $@
endif

%.res: %.a
	cat $< > $@

%.res: %.b
	cat $< > $@

w.res: w.b
	cat $< > $@

# No plan can state this rule for every name, so its targets are told by their
# names, and `sub/o-x` has a name like theirs and a rule of its own.
o-%: i-%
	echo $(subst x,y,$*) > $@

sub/o-x: sub/i-x
	cp $< $@
