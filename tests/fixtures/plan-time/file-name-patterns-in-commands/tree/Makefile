# A pattern of file names in a recipe line is its shell's to expand, when the line
# runs: the files there are then, whatever command is given them.

removed.txt:
	rm -rf ./composite-*
	echo done > $@

# A pattern that names no file stands as it is written, and `rm` has no such file.
nothing.txt:
	rm -f nosuch-*
	rm nosuch-* 2>/dev/null || echo none > $@

may-fail.txt:
	rm stale-*.tmp || true
	echo done > $@

in-a-branch.txt:
	if [ -d parts ]; then rm -f branch-?.tmp; fi
	echo done > $@

in-a-chain.txt:
	mkdir -p copied && cp parts/*.txt copied && cat copied/*.txt > $@

moved.txt:
	mkdir -p moved
	mv from-[ab].txt moved
	echo done > $@

given-to-a-tool.txt:
	jq -c . parts/*.json > $@

# In quotes, or after a backslash, a `*` is no pattern.
quoted.txt:
	rm -f 'composite-*' "parts/*.txt" parts/\*.txt
	echo "parts/*.txt" > $@
