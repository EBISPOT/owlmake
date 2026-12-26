FAST = false
X = main
ifeq ($(FAST),true)
include $(addsuffix .mk,fast)
endif
ifdef DEV
include dev.mk
endif
out.txt:
	echo "[$(X)] [$(Z)]" > $@
