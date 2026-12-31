# What the inner function makes of a run's version is no text the outer one can read.
VERSION ?= 3.1
MAJOR := $(firstword $(subst ., ,$(VERSION)))

out.txt:
	echo "$(MAJOR) of $(VERSION)" > $@
