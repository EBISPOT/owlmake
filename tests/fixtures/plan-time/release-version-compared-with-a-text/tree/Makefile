# The release version is told apart by two texts, one of them in a half of a switch.
VERSION = 2026-01-01
MIR = true

ifeq ($(VERSION),dev)
RELEASE = none
else
RELEASE = release $(VERSION)
endif

ifneq ($(MIR),true)
ifeq ($(strip $(VERSION)),old)
RELEASE = an old release
endif
endif

out.txt:
	echo "$(RELEASE)" > $@
