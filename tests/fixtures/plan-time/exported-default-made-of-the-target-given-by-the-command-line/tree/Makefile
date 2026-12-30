# Defaults the build exports, each made of the target: a run that gives one another value has
# that in the environment of every recipe.
export WHO ?= $@
export FROM ?= $(@F) in $(@D) from $<
export SEEN ?= $(shell head -n 1 $<)

all: out.txt sub/deep.txt one.seen own.txt
	echo "[$$WHO]" > $@

out.txt: in.txt
	echo "[$$WHO] [$$FROM] [$$SEEN]" > $@
	sh -c 'echo "$$WHO"' >> $@

sub/deep.txt: other.txt
	mkdir -p sub
	echo "[$$WHO] [$$FROM] [$$SEEN] [$(WHO)]" > $@

%.seen: %.txt
	echo "[$$WHO] [$$FROM] [$$SEEN]" > $@

own.txt: WHO = this one
own.txt: in.txt
	echo "[$$WHO] [$$FROM]" > $@
