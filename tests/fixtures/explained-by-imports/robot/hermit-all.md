## [x term](http://example.org/X) SubClassOf [Nothing](http://www.w3.org/2002/07/owl#Nothing) ##

  - [x term](http://example.org/X) SubClassOf [Y](http://example.org/Y)
    - [Y](http://example.org/Y) SubClassOf [D](http://example.org/D)
  - [x term](http://example.org/X) SubClassOf [Z](http://example.org/Z)
    - [Z](http://example.org/Z) SubClassOf [E](http://example.org/E)
  - [D](http://example.org/D) DisjointWith [E](http://example.org/E)


## [A](http://example.org/A) SubClassOf [Nothing](http://www.w3.org/2002/07/owl#Nothing) ##

  - [A](http://example.org/A) SubClassOf [x term](http://example.org/X)
    - [x term](http://example.org/X) SubClassOf [Y](http://example.org/Y)
      - [Y](http://example.org/Y) SubClassOf [D](http://example.org/D)
    - [x term](http://example.org/X) SubClassOf [Z](http://example.org/Z)
      - [Z](http://example.org/Z) SubClassOf [E](http://example.org/E)
  - [D](http://example.org/D) DisjointWith [E](http://example.org/E)

# Axiom Impact 
## Axioms used 2 times
- [x term](http://example.org/X) SubClassOf [Y](http://example.org/Y) [part.owl,edit.owl]
- [x term](http://example.org/X) SubClassOf [Z](http://example.org/Z) [part.owl,edit.owl]
- [Y](http://example.org/Y) SubClassOf [D](http://example.org/D) [other.owl,part.owl,edit.owl]
- [Z](http://example.org/Z) SubClassOf [E](http://example.org/E) [part.owl,edit.owl]
- [D](http://example.org/D) DisjointWith [E](http://example.org/E) [part.owl]

## Axioms used 1 times
- [A](http://example.org/A) SubClassOf [x term](http://example.org/X) [edit.owl]



# Ontologies used: 
- other.owl (http://example.org/other.owl)
- edit.owl (http://example.org/edit.owl)
- part.owl (http://example.org/part.owl)
