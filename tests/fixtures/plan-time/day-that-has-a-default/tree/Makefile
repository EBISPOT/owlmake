# The day has a default, and the plan is written under it where a conditional reads it.
TODAY ?= 2020-01-01

ifeq ($(TODAY),2020-01-01)
WHEN = then
else
WHEN = later
endif

out.txt:
	echo "$(WHEN) $(TODAY)" > $@
