ONT = t
SRC = $(ONT)-edit.ofn
ROBOT = robot
COMPONENTS = made
OTHER_SRC = $(patsubst %, components/%.owl, $(COMPONENTS))

all: $(ONT).owl

$(ONT).owl: $(SRC) $(OTHER_SRC)
	$(ROBOT) merge $(patsubst %, -i %, $^) -o $@

# No command of the ontology tool: the component is made where there is one, and
# committed.
components/%.owl:
	$(ROBOT) nosuch:command --table $*.tsv -o $@
