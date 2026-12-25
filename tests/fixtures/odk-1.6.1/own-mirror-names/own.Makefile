# The download of a mirror, needed for the copy it leaves.
$(TMPDIR)/ro-properties.txt: mirror-ro
	grep -o 'RO_[0-9]*' $(TMPDIR)/mirror-ro.owl | sort -u > $@

.PHONY: downloads
downloads: mirror-ro

# A mirror made from its download in a way of its own.
$(MIRRORDIR)/go.owl: mirror-go
	$(ROBOT) remove -i $(TMPDIR)/mirror-go.owl --select imports -o $@
