# One axiom that an RDF file states twice, over two blank nodes, can get another node number than ROBOT gives it

Suggested priority: low.

## What happens

`:C rdfs:subClassOf _:x , _:y`, where `_:x` and `_:y` are two restrictions of the same text, states one axiom twice. ROBOT writes the axiom with the number of one of the nodes, not always the first, and owlmake can choose the other. The numbers of the nodes after it then differ as well. What the file says is the same.

## What should happen

The number ROBOT gives. Which node it keeps was not worked out. ROBOT is not quite steady here: for 4 of the 30 documents that differ it wrote another file on a second run.

## Who is affected

RDF/XML and Turtle files that some other tool wrote with such a repetition. None of the released ontologies measured has one.

## Compared with

ROBOT 1.9.11, on 200 random documents: 77 state an axiom twice in this way, and 30 of those differ. The other 123 are all the same.
