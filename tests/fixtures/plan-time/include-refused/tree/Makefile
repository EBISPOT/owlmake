include *.mk
-include parts/$(wildcard [ab].mk)
sinclude $(shell cat which.txt)
include not-there.mk
-include ~/settings.mk
include open.inc
out.txt:
	echo "[$(X)]" > $@
