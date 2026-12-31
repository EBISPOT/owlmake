QUICK = false
out.txt:
	$(MAKE) inner.txt
	cat inner.txt > $@
inner.txt:
	if [ $(QUICK) = false ]; then echo "thorough" > $@; else echo "quick" > $@; fi
