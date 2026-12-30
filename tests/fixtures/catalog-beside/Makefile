# the repository's own lines name its catalog, and a line that starts the program by its name names none
ROBOT = robot --catalog catalog-v001.xml

all: variable.ofn here.ofn there.ofn first.ofn second.ofn later.ofn count.tsv list.tsv none.ofn

variable.ofn: there/a.ofn
	$(ROBOT) merge -i $< -o $@
here.ofn: edit.ofn
	robot merge -i $< -o $@
there.ofn: there/a.ofn
	robot merge -i $< -o $@
first.ofn: there/a.ofn plain.ofn
	robot merge -i there/a.ofn -i plain.ofn -o $@
second.ofn: there/a.ofn plain.ofn
	robot merge -i plain.ofn -i there/a.ofn -o $@
later.ofn: edit.ofn there/a.ofn
	robot relax -i edit.ofn merge -i there/a.ofn -o $@
count.tsv: there/a.ofn
	robot query -i $< --use-graphs true --query classes.rq $@
list.tsv: there/a.ofn
	robot export -i $< --header 'SubClass Of' --export $@
none.ofn: none/a.ofn
	robot merge -i $< -o $@
