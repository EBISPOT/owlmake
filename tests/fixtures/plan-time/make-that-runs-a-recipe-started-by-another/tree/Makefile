WHO ?= nobody
out.txt:
	if [ "$$MAKELEVEL" = 1 ]; then echo "asked by $(WHO)" > $@; else echo "under $$MAKELEVEL makes" > $@; fi
	if [ -n "$$MAKEOVERRIDES" ]; then echo "with assignments" >> $@; fi
	$(MAKE) below.txt
	cat below.txt >> $@
below.txt:
	echo "[$$MAKELEVEL] [$$MAKEOVERRIDES] [$${MFLAGS+has flags}]" > $@
