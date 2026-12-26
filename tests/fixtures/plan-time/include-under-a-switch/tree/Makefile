FAST = false
LONG = false
MODE = plain
X = main
ifeq ($(FAST),true)
include fast.mk
else
include slow.mk
endif
out.txt: part.txt
	echo "[$(X)] [$(MODE)]" > $@
	cat $< >> $@
