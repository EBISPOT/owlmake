# The version is the configuration's own, which the environment does not replace; the day
# is one it does.
VERSION = 3
TODAY ?= $(shell date +%Y-%m-%d)

all: a.txt

a.txt:
	echo "$(VERSION) $(TODAY)" > $@
