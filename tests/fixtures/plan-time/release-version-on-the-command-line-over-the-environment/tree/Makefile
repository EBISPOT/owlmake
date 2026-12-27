# The version comes from the command line, which stands over the environment; it is the day
# where neither gives it.
TODAY ?= $(shell date +%Y-%m-%d)
VERSION ?= $(TODAY)

all: a.txt

a.txt:
	echo "$(VERSION) $(TODAY)" > $@
