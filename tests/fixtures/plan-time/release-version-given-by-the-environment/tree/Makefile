# A caller gives the release version and the day in the environment, where the
# configuration has only a default for each.
VERSION ?= 3
TODAY ?= $(shell date +%Y-%m-%d)
FOLDER := releases/$(VERSION)

all: a.txt b.txt

a.txt:
	echo "$(FOLDER) $(VERSION) $(TODAY)" > $@

b.txt: a.txt
	echo "[$$VERSION] [$$TODAY]" | cat $< - > $@
