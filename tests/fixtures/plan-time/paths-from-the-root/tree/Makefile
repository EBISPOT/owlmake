# The directory a build runs in is known to the run, and so are the files there are.
LISTED := $(realpath data/a.txt data/b.txt ./data/../data)

out.txt:
	echo "$(LISTED)" | sed 's|$(CURDIR)|here|g' > $@
	echo "$(abspath data/../b.txt ./c//d/) $(abspath /usr/../bin)" | sed 's|$(CURDIR)|here|g' >> $@
	echo "[$(abspath $@)]" | sed 's|$(CURDIR)|here|g' >> $@
	cat $(realpath data/a.txt data/b.txt) >> $@
