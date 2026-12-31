# What the Gene Ontology's release workflow gives its make: the date of the release, whose
# default is a command between backticks, and the variables ahead of a command. Each line is the
# script's to run, so each has what the run gives.
all: products

SHELL=./stamp.sh
BASE = http://x.org
ROBOT_ENV = ROBOT_JAVA_ARGS=-Xmx1G
ROBOT = $(ROBOT_ENV) robot
RELEASEDATE ?= `date +%Y-%m-%d`
RELEASE_SUFFIX=
RELEASE_URIBASE = $(BASE)/releases/$(RELEASEDATE)$(RELEASE_SUFFIX)
FILES = x.owl n.txt

ifneq ($(filter products,$(MAKECMDGOALS)),)
ifeq ($(origin RELEASEDATE),file)
$(error products needs an explicit RELEASEDATE=YYYY-MM-DD)
endif
endif

.PHONY: products
products: $(FILES)
	mkdir -p out && cp $(FILES) out
	for f in $(FILES); do gzip -c -n $$f | gzip -dc > out/$$(basename $$f).copy || exit 1; done
	grep -h 'IRI\|versionInfo' x.owl | sort > out.txt

x.owl: up/ro.ofn
	$(ROBOT) annotate -i $< -V $(RELEASE_URIBASE)/$@ --annotation owl:versionInfo $(RELEASEDATE) -o $@

n.txt:
	$(ROBOT_ENV) sh -c 'echo "$$ROBOT_JAVA_ARGS for $(RELEASEDATE)$(RELEASE_SUFFIX)"' > $@
