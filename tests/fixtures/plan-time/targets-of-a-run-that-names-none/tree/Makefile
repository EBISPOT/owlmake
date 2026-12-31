# The targets a run names, in a recipe and compared whole.
ifeq ($(MAKECMDGOALS),out.txt last.txt)
WHOLE = both
endif
ifneq ($(filter-out out.txt,$(MAKECMDGOALS)),)
MORE = more
endif

out.txt last.txt:
	echo "$@ of [$(MAKECMDGOALS)] $(WHOLE) $(MORE) $(origin MAKECMDGOALS)" > $@
