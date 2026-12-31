WHO = me
SET = a
export GREETING = hello $(SET)
out.txt: $(SET).txt
	$(MAKE) inner.txt SET=b
	echo "$$GREETING" > $@
	cat inner.txt >> $@
inner.txt: $(SET).txt
	echo "inner $$GREETING" > $@
	cat $< >> $@
a.txt b.txt:
	echo $@ > $@
