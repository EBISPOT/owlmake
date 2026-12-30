# Text of a recipe, of a variable and of a name that reads as a reference of a plan's, some of it
# a variable of the recipe's own shell. It is text, and so is what a run gives that reads so.
VERSION = 3
WHO ?= me
T = {version} $(VERSION)
export TEXT = {today} $(WHO)
$(info says {version} $(WHO))
all: out.txt {version}.txt x.one
out.txt:
	echo x {param:Y} '$(T)' > $@
	version=k; echo $${version} $${WHO} "$$TEXT" >> $@
	echo '{version} {today} {stem} {each:name} {capture:1} {file:a} {!version} {curdir}' "$$(echo '{version}')" >> $@
	echo '{"version": 1}' | sed 's/{version}/$(VERSION)/; s/version/{version}/' >> $@
	echo $(subst {version},$(WHO),a{version}b) $(WHO) >> $@
	echo $(shell echo '{version} {today}') >> $@
{version}.txt:
	echo $@ > $@
%.one:
	for stem in a b; do echo $${stem} $* $@; done > $@
