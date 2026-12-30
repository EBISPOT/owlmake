# A line whose commands do nothing, or nothing but print, is a line of the recipe like any
# other: it runs, and a dry run prints it.
NONE =
.PHONY: rolled

out.txt: x.txt y.txt z.txt rolled made
	true
	cat x.txt y.txt z.txt > $@
	:

x.txt: in.txt
	true
	@true
	cp $< $@
	@:

y.txt: in.txt
	true || true
	true || touch never.txt
	-true
	true ; :
	mkdir -p folder
	cp $< $@

z.txt: in.txt
	pwd
	@ls -a
	date +%Y
	cp $< $@
	printf 'made %s\n' $@
	-pwd

# A target whose recipe is nothing else has a recipe: what needs it is made again.
rolled: x.txt
	true

made: in.txt
	:
