# An ontology command in an `if` reads the file its own `-i` names, whichever
# file the rule needs first, and opens it when the `if` has been decided.
named.ofn: a.ofn b.ofn
	if [ -f b.ofn ]; then robot convert -i b.ofn -o $@; fi

# `flag` appears after the plan is written.
chosen.ofn: a.ofn b.ofn
	if [ -f flag ]; then robot convert -i b.ofn -o $@; else robot convert -i a.ofn -o $@; fi

nested.ofn: a.ofn b.ofn
	if [ -f a.ofn ]; then if [ -f b.ofn ]; then robot convert -i b.ofn -o $@ || true; fi; fi

decided.ofn: a.ofn b.ofn
	if [ true = true ]; then robot convert -i b.ofn -o $@; fi

needs-nothing.ofn:
	if [ -f b.ofn ]; then robot convert -i b.ofn -o $@; fi

# A file a command before it in the `if` makes.
staged.ofn: a.ofn b.ofn
	if [ -f b.ofn ]; then robot convert -i b.ofn -o staged.tmp.ofn; robot merge -i staged.tmp.ofn -i a.ofn -o $@; fi

copied.ofn: a.ofn b.ofn
	if [ -f b.ofn ]; then cp b.ofn copied.tmp.ofn; robot convert -i copied.tmp.ofn -o $@; fi

# The target, as the line before the `if` wrote it.
merged-again.ofn: a.ofn b.ofn
	robot merge -i a.ofn -o $@
	if [ -f flag ]; then robot merge -i $@ -i b.ofn -o $@; fi

converted-again.ofn: a.ofn b.ofn
	robot convert -i a.ofn -o $@
	if [ -f flag ]; then robot merge -i $@ -i b.ofn convert -f ofn -o $@; fi

queried.ofn: a.ofn b.ofn
	robot convert -i a.ofn -o $@
	if [ -f flag ]; then robot query -i $@ -q classes.rq queried.csv; fi
