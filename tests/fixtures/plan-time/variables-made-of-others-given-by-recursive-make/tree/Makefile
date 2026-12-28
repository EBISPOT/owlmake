WHO = alice
GREETING = hello $(WHO)

out.txt:
	$(MAKE) one.txt GREETING=goodbye
	$(MAKE) two.txt WHO=bob
	cat one.txt two.txt > $@
	echo "$(GREETING)" >> $@

one.txt two.txt:
	echo "$(GREETING)" > $@
