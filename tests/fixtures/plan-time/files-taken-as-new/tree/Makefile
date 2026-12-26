# To take a file as new (`-W`) is to give it a date later than any other's. Its recipe
# runs where a date is not what decides: where it needs a phony target, or one whose
# recipe leaves no file.
ALL = b.txt p.txt n.txt o.txt q.txt h.txt
SAY = for f in *.txt; do [ $$f = out.txt ] || echo "$$f: `cat $$f`"; done >> $@

out.txt:
	$(MAKE) $(ALL)
	$(SAY)
	$(MAKE) -W p.txt q.txt TAKE=2
	$(SAY)
	$(MAKE) -W q.txt q.txt TAKE=3
	$(SAY)
	$(MAKE) -W n.txt -W o.txt n.txt o.txt TAKE=4
	$(SAY)
	$(MAKE) -W phony -W p.txt p.txt TAKE=5
	$(SAY)
	$(MAKE) -W h.txt h.txt TAKE=6
	$(SAY)
	$(MAKE) -W b.txt b.txt TAKE=8
	rm a.txt b.txt
	$(MAKE) -W a.txt b.txt TAKE=9
	$(SAY)
	rm b.txt
	$(MAKE) -W b.txt b.txt TAKE=10
	$(SAY)

TAKE = 1

a.txt:
	echo a $(TAKE) > $@
b.txt: a.txt
	echo b $(TAKE) > $@
.PHONY: phony group
phony:
	echo phony $(TAKE) >> phony.log
none:
	echo none $(TAKE) >> none.log
group: a.txt
p.txt: phony
	echo p $(TAKE) > $@
n.txt: none
	echo n $(TAKE) > $@
o.txt: | phony
	echo o $(TAKE) > $@
q.txt: p.txt
	echo q $(TAKE) > $@
h.txt: group
	echo h $(TAKE) > $@
