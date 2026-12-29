# Ontology comparison

## Left
- Ontology IRI: `http://example.org/m2`
- Version IRI: *None*
- Loaded from: `file:/home/user/owlmake/tests/fixtures/robot-1.9.11/diff-markdown-axioms.ofn`

## Right
- Ontology IRI: `http://example.org/diff-render`
- Version IRI: `http://example.org/diff-render/v1`
- Loaded from: `file:/home/user/owlmake/tests/fixtures/robot-1.9.11/diff-render-left.ofn`

### Ontology imports 



### Ontology annotations 



###  inverse (q) 
#### Removed
-  inverse ([q](http://example.org/m2#q)) SubPropertyOf:  inverse ([r](http://example.org/m2#r)) 



###  inverse (r) 
#### Removed
-  Irreflexive:  inverse ([r](http://example.org/m2#r)) 



### A `http://example.org/m2#A`
#### Removed
- [A](http://example.org/m2#A) [an ap](http://example.org/m2#ap) _:genid2147483648 

- Class: [A](http://example.org/m2#A) 

-  EquivalentClasses: [A](http://example.org/m2#A), [B](http://example.org/m2#B), [C](http://example.org/m2#C) 

- [A](http://example.org/m2#A) EquivalentTo [B](http://example.org/m2#B) or ([C](http://example.org/m2#C) and (not ([A](http://example.org/m2#A)))) 

- [A](http://example.org/m2#A) SubClassOf [d](http://example.org/m2#d) min 2 [string](http://www.w3.org/2001/XMLSchema#string) 

- [A](http://example.org/m2#A) SubClassOf not ([p](http://example.org/m2#p) some [B](http://example.org/m2#B)) 

- [A](http://example.org/m2#A) SubClassOf [p](http://example.org/m2#p) exactly 1 ([B](http://example.org/m2#B) or [C](http://example.org/m2#C)) 

- [A](http://example.org/m2#A) SubClassOf  inverse ([p](http://example.org/m2#p)) only (not ([B](http://example.org/m2#B))) 



### B `http://example.org/m2#B`
#### Removed
- Class: [B](http://example.org/m2#B) 

- [B](http://example.org/m2#B) HasKey [d](http://example.org/m2#d) , [e](http://example.org/m2#e) 

- [B](http://example.org/m2#B) SubClassOf [d](http://example.org/m2#d) some {"x"@en , 1.0 , "10.0"^^[double](http://www.w3.org/2001/XMLSchema#double)} 

- [B](http://example.org/m2#B) SubClassOf  inverse ([p](http://example.org/m2#p)) value [i](http://example.org/m2#i) 

- [B](http://example.org/m2#B) SubClassOf [d](http://example.org/m2#d) only  not (([boolean](http://www.w3.org/2001/XMLSchema#boolean) or [integer](http://www.w3.org/2001/XMLSchema#integer))) 



### C `http://example.org/m2#C`
#### Removed
- Class: [C](http://example.org/m2#C) 

- [C](http://example.org/m2#C) HasKey [p](http://example.org/m2#p) , [q](http://example.org/m2#q) 

- [C](http://example.org/m2#C) SubClassOf {[i](http://example.org/m2#i) , [j](http://example.org/m2#j) , [k](http://example.org/m2#k)} 



### Rules 
#### Removed
- ([integer](http://www.w3.org/2001/XMLSchema#integer) or [string](http://www.w3.org/2001/XMLSchema#string))(?y), swrlb:add(?y, 1, 2) -> [d](http://example.org/m2#d)(?z, ?y) 

-  -> [A](http://example.org/m2#A)(?x) 



### Z `http://example.org/diff-render#Z`

#### Added
- Class: [Z](http://example.org/diff-render#Z) 


### an ap `http://example.org/m2#ap`
#### Removed
- [an ap](http://example.org/m2#ap) [label](http://www.w3.org/2000/01/rdf-schema#label) "an ap" 

- [an ap](http://example.org/m2#ap) Domain [the doc](http://example.org/m2/doc) 

- AnnotationProperty: [an ap](http://example.org/m2#ap) 



### d `http://example.org/m2#d`
#### Removed
- DataProperty: [d](http://example.org/m2#d) 

- [d](http://example.org/m2#d) DisjointWith [e](http://example.org/m2#e) 

-  DisjointProperties: [d](http://example.org/m2#d), [e](http://example.org/m2#e), [f](http://example.org/m2#f) 

- EquivalentProperties: [d](http://example.org/m2#d), [e](http://example.org/m2#e), [f](http://example.org/m2#f) 

- EquivalentProperties: [d](http://example.org/m2#d), [e](http://example.org/m2#e) 



### e `http://example.org/m2#e`
#### Removed
- DataProperty: [e](http://example.org/m2#e) 



### f `http://example.org/m2#f`
#### Removed
- DataProperty: [f](http://example.org/m2#f) 



### i `http://example.org/m2#i`
#### Removed
- Individual: [i](http://example.org/m2#i) 

-  DifferentIndividuals: [i](http://example.org/m2#i), [j](http://example.org/m2#j), [k](http://example.org/m2#k) 

- [i](http://example.org/m2#i)  inverse ([p](http://example.org/m2#p)) [j](http://example.org/m2#j) 



### j `http://example.org/m2#j`
#### Removed
- Individual: [j](http://example.org/m2#j) 



### k `http://example.org/m2#k`
#### Removed
- Individual: [k](http://example.org/m2#k) 



### p `http://example.org/m2#p`
#### Removed
- ObjectProperty: [p](http://example.org/m2#p) 

-  DisjointProperties: [p](http://example.org/m2#p), [q](http://example.org/m2#q), [r](http://example.org/m2#r) 

-  EquivalentProperties: [p](http://example.org/m2#p), [q](http://example.org/m2#q), [r](http://example.org/m2#r) 

-  InverseFunctional: [p](http://example.org/m2#p) 

-  Symmetric: [p](http://example.org/m2#p) 



### q `http://example.org/m2#q`
#### Removed
-  Asymmetric: [q](http://example.org/m2#q) 

- ObjectProperty: [q](http://example.org/m2#q) 



### r `http://example.org/m2#r`
#### Removed
- ObjectProperty: [r](http://example.org/m2#r) 

-  Reflexive: [r](http://example.org/m2#r) 



### the doc `http://example.org/m2/doc`
#### Removed
- [the doc](http://example.org/m2/doc) [label](http://www.w3.org/2000/01/rdf-schema#label) "the doc" 

- [the doc](http://example.org/m2/doc) [an ap](http://example.org/m2#ap) _:genid2147483648 

