ODK_VERSION_MAKEFILE = v1.7.0
CLEAN ?= simple

ALL = by-name.obo in-capitals.obo staged.obo staged-as-text.txt staged-as-owl.owl first-of-a-chain.obo again.obo \
      after-a-command.obo allowed-to-fail.obo terms.cleaned.obo by-a-variable.obo in-a-test.obo with-a-prefix.obo \
      stated-otherwise.obo not-obo.owl plain-as-owl.owl owltools.obo owltools.txt owltools-by-name.obo owltools-in-capitals.obo

all: $(ALL)

by-name.obo: terms.ofn
	robot convert -i $< --clean-obo simple -o $@
in-capitals.obo: terms.ofn
	robot convert -i $< --clean-obo simple --format OBO -o $@
staged.obo: terms.ofn
	robot convert -i $< --clean-obo simple --output $@.tmp.obo && mv $@.tmp.obo $@
staged-as-text.txt: terms.ofn
	robot convert -i $< --clean-obo simple -o staged.tmp.obo && mv staged.tmp.obo $@
staged-as-owl.owl: terms.ofn
	robot convert -i $< --clean-obo simple -o $@.tmp.obo && mv $@.tmp.obo $@
first-of-a-chain.obo: terms.ofn
	robot convert -i $< --clean-obo simple -o $@ annotate --annotation rdfs:comment later -o chained.obo
again.obo: terms.ofn
	robot convert -i $< --clean-obo simple -o again.side.obo convert -o $@
after-a-command.obo: terms.ofn
	robot annotate -i $< --annotation rdfs:comment first convert --clean-obo 'simple merge-comments' -o $@
allowed-to-fail.obo: terms.ofn
	robot convert -i $< --clean-obo strict -o $@ || true
%.cleaned.obo: %.ofn
	robot convert -i $< --clean-obo simple -o $@
by-a-variable.obo: terms.ofn
	robot convert -i $< --clean-obo $(CLEAN) -o $@
in-a-test.obo: terms.ofn
	if [ -f $< ]; then robot convert -i $< --clean-obo simple -o $@; fi
with-a-prefix.obo: clean.ofn
	robot --add-prefix "ex: http://example.org/" convert -i $< --clean-obo simple -o $@
stated-otherwise.obo: terms.ofn
	robot convert -i $< --clean-obo simple --format owl -o $@
not-obo.owl: terms.ofn
	robot convert -i $< --clean-obo simple -o $@
plain-as-owl.owl: clean.ofn
	robot convert -i $< -o $@.tmp.obo && mv $@.tmp.obo $@
owltools.obo: clean.ofn
	owltools $< -o -f obo --no-check $@
owltools.txt: clean.ofn
	owltools $< -o -f obo $@
owltools-by-name.obo: clean.ofn
	owltools $< -o $@
owltools-in-capitals.obo: clean.ofn
	owltools $< -o -f OBO $@
