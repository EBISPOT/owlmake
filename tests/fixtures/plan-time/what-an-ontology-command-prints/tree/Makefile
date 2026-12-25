# What an ontology command prints goes to the file its line names, wherever the command stands.
whole-line.txt: a.ofn
	robot verify -i a.ofn --queries nothing.rq -O . > $@

tolerated.txt: a.ofn
	robot verify -i a.ofn --queries nothing.rq -O . > $@ || true

tolerated-failing.txt: a.ofn
	robot verify -i a.ofn --queries classes.rq -O . > $@ || true

before-and.txt: a.ofn
	robot verify -i a.ofn --queries nothing.rq -O . > $@ && echo passed >> $@

after-and.txt: a.ofn
	echo started > after-and.log && robot verify -i a.ofn --queries nothing.rq -O . > $@

before-a-semicolon.txt: a.ofn
	robot verify -i a.ofn --queries nothing.rq -O . > $@ ; echo done >> $@

answered.txt: a.ofn
	robot verify -i a.ofn --queries classes.rq -O . > $@ || echo failed >> $@

in-an-if.txt: a.ofn
	if [ -f a.ofn ]; then robot verify -i a.ofn --queries nothing.rq -O . > $@; fi

added.txt: a.ofn
	echo first > $@
	robot verify -i a.ofn --queries nothing.rq -O . >> $@

two-files.txt: a.ofn
	robot verify -i a.ofn --queries nothing.rq -O . > two-files.log
	robot verify -i a.ofn --queries classes.rq --fail-on-violation false -O . > $@

compared.txt: a.ofn b.ofn
	robot diff --left a.ofn --right b.ofn > $@ || true

# The command prints nothing, and its line names a file all the same.
beside.ofn: a.ofn b.ofn
	robot merge -i a.ofn -i b.ofn -o $@ > beside.log && echo merged >> beside.log
	robot annotate -i $@ --ontology-iri http://example.org/c.owl -o $@

nothing-printed.ofn: a.ofn
	robot convert -i a.ofn -o $@ > nothing-printed.log || true

discarded.ofn: a.ofn
	robot convert -i a.ofn -o $@ > /dev/null && echo discarded > discarded.log
