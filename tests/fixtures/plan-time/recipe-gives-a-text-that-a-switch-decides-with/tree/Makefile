# A variable the configuration assigns selects a rule by a text, beside a switch that has a
# part in the same file. Recipes give a make the text with the switch on and off.
MIR = false
HOW = plain

out.txt:
	$(MAKE) made.txt
	mv made.txt first.txt
	$(MAKE) MIR=true made.txt
	mv made.txt second.txt
	$(MAKE) HOW=marked made.txt
	mv made.txt third.txt
	$(MAKE) MIR=true HOW=marked made.txt
	cat first.txt second.txt third.txt made.txt > $@

ifeq ($(MIR),true)
ifeq ($(HOW),marked)
made.txt: a.in b.in
	sed 's/^/marked /' $^ > $@
else
made.txt: a.in
	cat $^ > $@
endif
else
made.txt: b.in
	cat $^ > $@
endif
