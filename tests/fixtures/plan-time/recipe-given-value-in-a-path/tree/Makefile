NOTE = a.txt
out.txt:
	$(MAKE) note NOTE=b.txt
	$(MAKE) note NOTE=c.txt
	cat b.txt c.txt > $@
note:
	echo noted > $(NOTE)
