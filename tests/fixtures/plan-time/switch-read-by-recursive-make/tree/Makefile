IMP = true
out.txt:
	$(MAKE) inner.txt
	cat inner.txt > $@
ifeq ($(IMP),true)
inner.txt:
	echo "fresh" > $@
else
inner.txt:
	echo "kept" > $@
endif
