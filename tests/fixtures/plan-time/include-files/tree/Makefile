# The rules and the variables of this build are in several files.
PART = parts
X = before
include $(PART)/names.mk \
  parts/rules.mk # both have to be there
X := $(X) after

out.txt: from-it.txt text.up
	echo "[$(X)] [$(Y)] [$(DEEP)]" > $@
	cat $^ >> $@
	$(SAY)

# There, and made of nothing: no build makes it.
parts/deeper.mk:
	echo "DEEP = made" > $@
