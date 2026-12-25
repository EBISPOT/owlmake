# The download of a mirror, needed for the copy it leaves.
$(TMPDIR)/ro-properties.txt: mirror-ro
	grep -o 'RO_[0-9]*' $(TMPDIR)/mirror-ro.owl | sort -u > $@

.PHONY: downloads
downloads: mirror-ro
