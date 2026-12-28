# `ifdef` asks no more of the release version and of the day than whether each is any text.
VERSION = 2026-01-01
TODAY ?= 2026-02-02
MIR = true

ifdef VERSION
RELEASE = release $(VERSION)
endif

ifeq ($(MIR),true)
ifndef TODAY
RELEASE = no day
endif
endif

out.txt:
	echo "$(RELEASE) of $(TODAY)" > $@
