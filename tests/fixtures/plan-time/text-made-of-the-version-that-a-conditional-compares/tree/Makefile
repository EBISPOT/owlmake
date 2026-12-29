# A conditional compares texts made of the version. `r$(VERSION)` is `r4` for one version alone,
# `v$(VERSION)` is never `release`, and is the TAG whatever the version is.
VERSION ?= 3
TAG = v$(VERSION)

ifeq (r$(VERSION),r4)
FOUR = four
else
FOUR = another
endif
ifeq ($(TAG),release)
NAMED = named
else
NAMED = numbered
endif
ifeq (v$(VERSION),$(TAG))
SAME = same
else
SAME = other
endif

out.txt:
	echo "$(FOUR) $(NAMED) $(SAME) $(TAG)" > $@
