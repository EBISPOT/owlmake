# One run of a recipe makes the files of a rule with `&:`, and `$@` is the one that made it run.
NAMED = made for $(@F)

out.txt: d/b.txt d/a.txt
	cat $^ log.txt > $@

d/a.txt d/b.txt d/c.txt &: c.txt
	mkdir -p d
	echo "$(NAMED)" >> log.txt
	echo "a, $(NAMED)" > d/a.txt
	echo "b, $(NAMED)" > d/b.txt
	cp $< d/c.txt

two.txt: V = own
one.txt two.txt &: c.txt
	echo "$(V) for $<" | tee one.txt > two.txt
