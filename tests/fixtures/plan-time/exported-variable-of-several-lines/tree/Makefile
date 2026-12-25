define TEXT
line one

line "three" $(WHO)
endef
WHO = me
export TEXT
export define OTHER
* test: x
endef
out.txt:
	echo "$$TEXT" > $@
	echo "$$OTHER" >> $@
