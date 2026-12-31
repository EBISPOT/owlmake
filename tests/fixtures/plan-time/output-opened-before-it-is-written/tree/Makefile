# A shell opens the file a command's output goes to before it runs the command, so the file is there, and empty,
# whatever comes of the command. `sort -o` opens it once everything has been read.
goal: missing.txt

missing.txt:
	cat nosuch.in > missing.cat.txt || true
	-cat nosuch.in > missing.dash.txt
	cat nosuch.in >> missing.added.txt || true
	sort nosuch.in > missing.sort.txt || true
	-sort -u nosuch.in > missing.unique.txt
	-sort nosuch.in -o missing.never.txt
	echo made > $@

target.txt:
	cat nosuch.in > $@ || true

sorted-target.txt:
	-sort nosuch.in > $@

# What was there before goes, but for what `>>` adds to and `sort -o` never comes to write.
before.txt:
	echo before > before.cat.txt
	-cat nosuch.in > before.cat.txt
	echo before > before.sort.txt
	-sort nosuch.in > before.sort.txt
	echo before > before.added.txt
	-cat nosuch.in >> before.added.txt
	echo before > before.kept.txt
	-sort nosuch.in -o before.kept.txt
	echo made > $@

# Every file that is there is read.
others.txt:
	-cat b.in nosuch.in a.in > others.cat.txt
	-cat nosuch.in b.in >> others.cat.txt
	-sort b.in nosuch.in a.in > others.sort.txt
	echo made > $@

several.txt:
	sort b.in a.in > $@
	sort -u a.in b.in a.in >> several.unique.txt
	sort -u b.in a.in b.in > several.once.txt
	sort b.in a.in -o several.into.txt

every-file.txt: b.in a.in c.in
	sort $^ > $@

# A file that is its own output has been emptied by the time it is read.
itself.txt:
	cp b.in itself.cat.txt
	cat itself.cat.txt a.in > itself.cat.txt
	cp b.in itself.later.txt
	-cat a.in itself.later.txt > itself.later.txt
	cp b.in itself.added.txt
	-cat itself.added.txt a.in >> itself.added.txt
	cp b.in itself.sort.txt
	sort itself.sort.txt > itself.sort.txt
	cp b.in itself.into.txt
	sort itself.into.txt a.in -o itself.into.txt
	echo made > $@

lists.txt:
	cat nosuch.in > lists.first.txt || cat a.in > lists.answer.txt
	if cat nosuch.in > lists.test.txt; then cat a.in > lists.never.txt; else cat b.in > lists.else.txt; fi
	-cat nosuch.in > lists.and.txt && cat a.in > lists.never.txt
	echo made > $@

# A line ends at its line feed, and holds a carriage return before it.
lines.txt:
	sort returns.in > $@
	sort -u returns.in > lines.once.txt
	sort no-end.in > lines.end.txt
	sort blank.in > lines.blank.txt
