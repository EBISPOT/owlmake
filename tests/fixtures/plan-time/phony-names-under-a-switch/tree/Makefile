# A name is phony in the runs that have a line which says so, whether or not the rule of the
# name stands under the switch as well. There its recipe runs though a file has its name, and
# what needs it is made again. In every other run the name is that of a file.
X = true
ENDS = when-on.end when-off.end no-rule.end ordered.end

out.txt:
	touch -d 2020-01-01 a.txt
	touch -d 2020-01-02 when-on when-off no-rule ordered
	touch -d 2020-01-03 $(ENDS)
	echo "on" >> runs.txt
	$(MAKE) $(ENDS)
	touch -d 2020-01-03 $(ENDS)
	echo "off" >> runs.txt
	$(MAKE) $(ENDS) X=false
	rm no-rule
	echo "off, and no file" >> runs.txt
	$(MAKE) no-rule.end X=false || echo "nothing makes no-rule" >> runs.txt
	cat $(ENDS) > $@

ifeq ($(X),true)
.PHONY: when-on no-rule
else
.PHONY: when-off ordered
endif

when-on when-off ordered: a.txt
	echo $@ >> runs.txt

when-on.end: when-on
when-off.end: when-off
no-rule.end: no-rule
ordered.end: a.txt | ordered
$(ENDS):
	echo $@ >> runs.txt
	cp a.txt $@
