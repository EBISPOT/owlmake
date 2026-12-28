# A list of disjoint properties is lost where it holds an inverse and a data property

Suggested priority: low
Found while fixing #730.

## What happens

`owl:AllDisjointProperties` over `( :p [ owl:inverseOf :p ] :q )`, where `:p` is an object property and `:q` a data property, gives no axiom. Nothing is logged.

## What should happen

ROBOT 1.9.11 takes the kind of the first member for all of them, and writes `DisjointObjectProperties(:p :q ObjectInverseOf(:p))`.

## Who is affected

Such a list is a mistake in the file, and no real file is known to have one. The axiom goes without a word, so nobody sees the mistake.

## How to reproduce

`in.ttl`:

    @prefix : <http://ex.org/#> .
    @prefix owl: <http://www.w3.org/2002/07/owl#> .
    <http://ex.org/o> a owl:Ontology .
    :p a owl:ObjectProperty .
    :q a owl:DatatypeProperty .
    [ a owl:AllDisjointProperties ; owl:members ( :p [ owl:inverseOf :p ] :q ) ] .

Then `om convert -i in.ttl -o out.ofn`, and the same with `robot`.
