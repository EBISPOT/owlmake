WHO ?= nobody
TEAM = the build
out.txt:
	WHO=me $(MAKE) below.txt
	cp below.txt first.txt
	rm below.txt
	WHO='some one' TEAM=mine $(MAKE) below.txt
	cat first.txt below.txt > $@
below.txt:
	echo "[$(WHO)] [$$WHO] [$(TEAM)] [$$TEAM]" > $@
