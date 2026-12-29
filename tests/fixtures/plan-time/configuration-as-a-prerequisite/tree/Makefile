# Targets that are to be made again when the build changes.
include parts/settings.mk

all: out.txt log.txt list.txt copy.log

out.txt: Makefile src.txt
	cat src.txt > $@
log.txt: src.txt | parts/settings.mk
	echo $(NAME) > $@
list.txt: $(MAKEFILE_LIST)
	echo "made of $(words $^) files" > $@
%.log: %.txt Makefile
	cp $< $@
copy.txt:
	echo $(NAME) > $@
