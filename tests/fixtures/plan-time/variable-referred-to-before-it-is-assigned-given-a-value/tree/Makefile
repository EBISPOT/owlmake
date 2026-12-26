EARLY := [$(WHO)]
WHO = assigned
FIRST := [$(TAG)]
TAG := v1
MORE := [$(LIST)]
LIST = a b
LIST += c
export SEEN := [$(HOST)]
HOST = here
out.txt:
	echo "$(EARLY) $(WHO)" > $@
	echo "$(FIRST) $(TAG)" >> $@
	echo "$(MORE) $(LIST)" >> $@
	echo "$$SEEN $(HOST)" >> $@
	$(MAKE) below.txt TAG=v2
	cat below.txt >> $@
below.txt:
	echo "$(EARLY) $(WHO) $(FIRST) $(TAG)" > $@
