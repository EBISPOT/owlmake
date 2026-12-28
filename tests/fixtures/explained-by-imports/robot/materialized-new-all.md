## [X](http://example.org/X) SubClassOf [Nothing](http://www.w3.org/2002/07/owl#Nothing) ##

  - [X](http://example.org/X) SubClassOf [Y](http://example.org/Y)
    - [Y](http://example.org/Y) SubClassOf [r](http://example.org/r) some [V](http://example.org/V)
  - [X](http://example.org/X) SubClassOf [r](http://example.org/r) only [W](http://example.org/W)
  - [V](http://example.org/V) DisjointWith [W](http://example.org/W)


## [B](http://example.org/B) SubClassOf [Nothing](http://www.w3.org/2002/07/owl#Nothing) ##

  - [B](http://example.org/B) SubClassOf [X](http://example.org/X)
    - [X](http://example.org/X) SubClassOf [Y](http://example.org/Y)
      - [Y](http://example.org/Y) SubClassOf [r](http://example.org/r) some [V](http://example.org/V)
    - [X](http://example.org/X) SubClassOf [r](http://example.org/r) only [W](http://example.org/W)
  - [V](http://example.org/V) DisjointWith [W](http://example.org/W)

# Axiom Impact 
## Axioms used 2 times
- [X](http://example.org/X) SubClassOf [Y](http://example.org/Y) [whole.owl]
- [X](http://example.org/X) SubClassOf [r](http://example.org/r) only [W](http://example.org/W) []
- [Y](http://example.org/Y) SubClassOf [r](http://example.org/r) some [V](http://example.org/V) []
- [V](http://example.org/V) DisjointWith [W](http://example.org/W) []

## Axioms used 1 times
- [B](http://example.org/B) SubClassOf [X](http://example.org/X) [whole.owl]



# Ontologies used: 
- whole.owl (http://example.org/whole.owl)
