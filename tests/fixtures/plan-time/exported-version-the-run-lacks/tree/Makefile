VERSION = $(shell cat version.txt)
export VERSION
export RELEASE = v$(VERSION)
export SAID = $(shell echo "is $(VERSION)")
out.txt: a.txt
	echo "[$$VERSION] [$$RELEASE] [$$SAID]" > $@
