# With two jobs what a file of the release needs is made side by side, so `slow.txt` is made
# though `fails.txt`, which is named before it, fails while it is.
ONT = x
ASSETS = v.owl w.owl
RELEASE_ASSETS = $(ASSETS)
all: $(ASSETS)

v.owl: src.txt
	cat $^ > $@
w.owl: fails.txt slow.txt
	cat $^ > $@
fails.txt:
	sleep 0.6
	false
slow.txt:
	sleep 0.2
	echo "slow" > $@

out.txt:
	-sh two-jobs.sh all
	ls *.owl *.txt > $@
