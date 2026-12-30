# A recipe gives the make of another build a value, of a variable that build tests or reads at
# once. That build's plan states it, whichever make hands it on.
V = 1

out.txt:
	$(MAKE) -f sub.mk part.txt X=b
	$(MAKE) -f sub.mk plain.txt
	$(MAKE) -C deep out.txt X=b
	cd deep && $(MAKE) again.txt X="b d"
	$(MAKE) -f sub.mk chain.txt Z=2
	cat part.txt plain.txt deep/out.txt deep/again.txt deep/chain.txt back.txt > $@

ifeq ($(V),2)
back.txt:
	echo "back with $(V)" > $@
else
back.txt:
	echo "back without" > $@
endif
