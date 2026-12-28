# A list of disjoint classes or properties is lost when the RDF gives the list's node a name

Suggested priority: medium
Found while fixing #730.

## What happens

`:n a owl:AllDisjointClasses ; owl:members ( :p :q :r )` says that three classes are disjoint. Where the node has a name (`:n`) and not `[ … ]`, owlmake drops the disjointness. It writes `:n` as an individual of a class called `owl:AllDisjointClasses`, and says nothing about it. The same goes for `owl:AllDisjointProperties`.

## What should happen

ROBOT 1.9.11 writes `DisjointClasses(:p :q :r)`, and no individual.

## Who is affected

RDF files that name these nodes. Tools built on the OWL API do not, but files made by scripts can. A disjointness that goes missing makes a reasoner miss errors.

## How to reproduce

`in.ttl`:

    @prefix : <http://ex.org/#> .
    @prefix owl: <http://www.w3.org/2002/07/owl#> .
    <http://ex.org/o> a owl:Ontology .
    :p a owl:Class .
    :q a owl:Class .
    :r a owl:Class .
    :n a owl:AllDisjointClasses ; owl:members ( :p :q :r ) .

Then `om convert -i in.ttl -o out.ofn`, and the same with `robot`.
