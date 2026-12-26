EARLY := $(WHO)
WHO = assigned
ifeq ($(MODE),fast)
half.txt:
	echo "the fast half" > $@
else
half.txt:
	echo "the other half" > $@
endif
MODE = plain
early.txt:
	echo "early [$(EARLY)], now [$(WHO)]" > $@
out.txt: half.txt early.txt
	cat half.txt early.txt > $@
	rm half.txt early.txt
	$(MAKE) half.txt early.txt
	cat half.txt early.txt >> $@
