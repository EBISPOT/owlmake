WHO ?= nobody
IMP ?= true
TAG = assigned
export TAG
out.txt:
	$(MAKE) below.txt
	cp below.txt $@
ifeq ($(IMP),true)
below.txt:
	echo "imports on, asked by $(WHO)" > $@
else
below.txt:
	echo "imports off, asked by $(WHO)" > $@
	echo "[$$ZED] [$$TAG] [$(PLACE)]" >> $@
	$(MAKE) deeper.txt PLACE=there
	cat deeper.txt >> $@
endif
deeper.txt:
	echo "[$$ZED] [$$TAG] [$(PLACE)] asked by $(WHO)" > $@
