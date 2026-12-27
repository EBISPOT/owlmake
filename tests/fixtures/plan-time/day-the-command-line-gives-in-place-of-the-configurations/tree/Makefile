# The command line names the day, in place of the one the configuration gives, in what is
# read at once, in a name and in a recipe; the version is made of it.
TODAY = 2020-01-01
VERSION = v$(TODAY)
FOLDER := releases/$(TODAY)

all: a.txt $(FOLDER)/b.txt

a.txt:
	echo "$(FOLDER) $(VERSION) $(TODAY)" > $@

$(FOLDER)/b.txt:
	mkdir -p $(@D)
	echo "$(TODAY)" > $@
