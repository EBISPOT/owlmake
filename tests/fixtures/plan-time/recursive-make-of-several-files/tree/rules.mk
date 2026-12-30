NOW := [$(X)]
X ?= from rules

other.txt:
	echo "$(NOW) $(X) $(WHO), $(FILES), $(MAKEFILE_LIST)" > $@
	cat words.txt >> $@

part.txt: values.mk
	echo "$(NOW) $(X) $(WHO), $(FILES), $(MAKEFILE_LIST)" > $@
	cat words.txt >> $@
	$(MAKE) -f values.mk -f rules.mk again.txt

again.txt:
	echo "again $(X) $(WHO)" > $@
	cat again.txt >> part.txt
