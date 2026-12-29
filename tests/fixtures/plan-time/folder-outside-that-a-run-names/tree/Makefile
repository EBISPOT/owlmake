# A folder outside the repository that a run names, as the image of a build tool sets it in
# its environment: what a rule reads there is a prerequisite no rule of the build makes.
RESOURCES ?= /nowhere/resources
MAP = tmp/map.txt
all: out.txt pair.x pair.y sub.txt

$(MAP): $(RESOURCES)/map.txt
	mkdir -p tmp
	cp $< $@

out.txt: $(MAP) $(RESOURCES)/lists/terms.txt | $(RESOURCES)/map.txt
	cat $^ > $@
	echo "by $(RESOURCES), with $|" >> $@

pair.x pair.y: pair.%: $(RESOURCES)/map.txt
	(echo $*; cat $<) > $@

# One that nothing of the build waits for, and a make that names another folder.
sub.txt:
	if [ -f $(RESOURCES)/lists/none.txt ]; then echo there; else echo none; fi > $@
	cp $(RESOURCES)/lists/terms.txt own.txt
	$(MAKE) other.txt RESOURCES=other

other.txt: $(RESOURCES)/map.txt
	cp $< $@
