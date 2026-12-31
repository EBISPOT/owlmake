A = 1
B = 1
out.txt:
	$(MAKE) mid.txt A=2
	cat mid.txt > $@
mid.txt:
	$(MAKE) inner.txt B=2
	cat inner.txt > $@
inner.txt:
	echo "a=$(A) b=$(B)" > $@
