# Recipe lines whose redirections are other than one plain `> FILE` at the end.

# A file descriptor after `>&` is no program, and the lines run as the shell runs them.
merged.txt:
	ls nosuch > $@ 2>&1 || true
	grep b in.txt >> $@ 2>&1 || true
note.txt:
	echo note >&2
	echo note 1>&2
	echo hi > $@

# A message is the words of `echo`, whatever redirections stand among them.
quiet.txt:
	echo hi > $@ 2>/dev/null
quiet-first.txt:
	echo hi 2>/dev/null > $@
glued.txt:
	echo hi >$@
glued-to-word.txt:
	echo hi>$@
numbered.txt:
	echo hi 1> $@
numbered-glued.txt:
	echo hi 1>$@
leading.txt:
	> $@ echo hi
merged-echo.txt:
	echo hi > $@ 2>&1
merged-first.txt:
	echo hi 2>&1 > $@
clobber.txt:
	echo hi >| $@
appended.txt:
	echo one > $@
	echo two >> $@ 2>/dev/null
	echo three 1>>$@
quoted.txt:
	echo ">" x "2>/dev/null" '<' > $@
digits-in-word.txt:
	echo a2>$@
error-log.txt:
	echo hi > $@ 2> error-log.err

# `&` ends a command, so `&>` is no redirection: the command before it runs in the
# background, and `>` empties the file.
background.txt:
	echo hi &> $@

# What a command reads from `<` is its input, and never a file named `<`.
sorted.txt:
	sort < in.txt > $@ 2>&1
sorted-plain.txt:
	sort < in.txt > $@
sorted-quiet.txt:
	sort in.txt > $@ 2>/dev/null
sorted-glued.txt:
	sort in.txt >$@
sorted-output.txt:
	sort -o $@ < in.txt
cat-quiet.txt:
	cat in.txt > $@ 2>/dev/null
cat-stdin.txt:
	cat < in.txt > $@
cat-glued.txt:
	cat in.txt >$@
head-glued.txt:
	head -n 1 in.txt >$@
uniq-numbered.txt:
	uniq in.txt 1> $@
tail-stdin.txt:
	tail -n 1 < in.txt > $@

# A file operation is not given a redirection as one of its paths.
copied.txt:
	cp in.txt $@ 2>/dev/null
moved.txt:
	echo moved > moved.tmp
	mv moved.tmp $@ 2>/dev/null
touched.txt:
	touch $@ 2>/dev/null
made.txt:
	mkdir -p made 2>/dev/null
	echo made > made/inside.txt
	cp made/inside.txt $@
removed.txt:
	echo gone > removed.tmp
	rm -f removed.tmp 2>/dev/null
	ls removed.tmp > $@ 2>&1 || true
