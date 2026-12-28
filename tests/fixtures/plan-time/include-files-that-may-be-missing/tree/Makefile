-include local.mk not-there.mk
sinclude shared.mk nor-this.mk
include $(wildcard site.mk none.mk)
-include $(NONE)
include
out.txt:
	echo "[$(LOCAL)] [$(SHARED)] [$(SITE)]" > $@
