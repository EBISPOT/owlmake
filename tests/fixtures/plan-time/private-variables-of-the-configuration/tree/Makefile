private NAME = data
private NAME += more
LISTED := $(NAME)
LATER = <$(NAME)>
export private KIND = plain
private SAY = said $(1)
private OWN = shared

out.txt: OWN += own
out.txt: AT_ONCE := [$(NAME)]
out.txt: $(firstword $(NAME)).txt
	echo "$(LISTED) - $(NAME) - $(LATER) - $(AT_ONCE)" > $@
	echo "$(call SAY,this) - $(NAME:%=x%) - $(if $(NAME),read,not read)" >> $@
	echo "$(OWN) - $(KIND) - $$KIND" >> $@
	cat $< >> $@

data.txt:
	echo "made: $(NAME)" > $@
