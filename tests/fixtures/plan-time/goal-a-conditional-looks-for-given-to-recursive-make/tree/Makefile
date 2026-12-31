# A release has to be given its day, and is told from any other build by the target it is
# asked for.
DAY ?= `echo today`

all: out.txt

ifneq ($(filter release,$(MAKECMDGOALS)),)
ifeq ($(origin DAY),file)
$(error release needs an explicit DAY=YYYY-MM-DD)
endif
KIND = release
else
KIND = build
endif

out.txt:
	echo "a $(KIND) of $(DAY)" > $@

release: out.txt
	cp out.txt release.txt

parts:
	$(MAKE) release DAY=2024-01-02
