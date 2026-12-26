# A rule over the files of a folder, whose recipe assigns the name it is run for and adds
# it to a list the recipes after it read.
OUT = $(patsubst in/%.txt,out/%.txt,$(wildcard in/*.txt))

out.txt: $(OUT)
	echo "$(SEEN)" > $@

$(OUT): out/%.txt: in/%.txt
	$(eval NAME := $*)
	$(eval SEEN += $(NAME))
	mkdir -p out
	echo "$(NAME) of $(SEEN)" > $@
