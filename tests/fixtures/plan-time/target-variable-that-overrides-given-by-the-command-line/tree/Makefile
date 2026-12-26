own.txt: override WHAT = own
own.txt:
	echo "[$(WHAT)] [$$WHAT]" > $@
other.txt:
	echo "[$(WHAT)] [$$WHAT]" > $@
out.txt: own.txt other.txt
	cat own.txt other.txt > $@
