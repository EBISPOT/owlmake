ifneq ($(wildcard flag.txt),)
MODE = flagged
else
MODE = plain
endif

out.txt: v.txt
	echo "$(MODE) $(shell head -1 v.txt)" > $@
