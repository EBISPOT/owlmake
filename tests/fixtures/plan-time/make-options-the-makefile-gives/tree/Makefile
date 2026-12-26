MAKEFLAGS += -k --warn-undefined-variables --no-print-directory
out.txt:
	$(MAKE) every || true
	if [ -f after.txt ]; then echo "went on past the one that failed" > $@; else echo "stopped" > $@; fi
.PHONY: every
every: fails.txt after.txt
fails.txt:
	false
after.txt:
	echo made > $@
