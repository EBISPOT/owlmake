# Each half of the conditional gives the variable another value, or none.
QUICK = true
N = HOW
HOW = neither
FULL = kept
ifeq ($(QUICK),true)
$(N) = quickly
undefine FULL
else
$(N) = slowly
endif
out.txt:
	if [ "$(HOW)" = slowly ]; then echo "slow"; fi > $@
	echo "$(HOW), [$(FULL)]" >> $@
