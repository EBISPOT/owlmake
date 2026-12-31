ROBOT = robot
CHECKS = $(wildcard q/*-check.sparql)

all: results/names.txt folder.txt

# The query that is named, and the ones a folder holds, each write a file whose
# extension is the form of the query.
results/names.txt: in.ofn q/named.sparql $(CHECKS)
	mkdir -p results
	$(ROBOT) query -i in.ofn --queries q/named.sparql $(CHECKS) --output-dir results/
	ls results | grep -v names > $@

folder.txt: in.ofn q/named.sparql
	$(ROBOT) query -i in.ofn --queries q/named.sparql
	ls named.* > $@
