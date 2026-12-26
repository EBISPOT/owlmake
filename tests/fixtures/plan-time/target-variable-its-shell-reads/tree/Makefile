own.txt: WHAT = own
own.txt:
	echo "[$$WHAT]" > $@
out.txt: own.txt
	cat own.txt > $@
	echo "[$$WHAT]" >> $@
