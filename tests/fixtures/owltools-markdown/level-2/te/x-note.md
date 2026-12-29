
## Class : note

 * *IRI* = http://example.org/x#note
 * *Label* = note

## Synonyms


## Cross-references


## Subsets


## SuperProperties

 * [core-note](../../te/core-note.md)
 * [x-remark](../../rk/x-remark.md)

## SubProperties


## Other Logical Axioms


## Other Annotations

 * *[x-remark](../../rk/x-remark.md)* = of an annotation property
 * *[rdf-schema-label](../../el/rdf-schema-label.md)* = note

## Usage

 * -
 * -
 * AnnotationPropertyDomain(<http://example.org/x#note> <http://purl.obolibrary.org/obo/T_1>)
 * AnnotationPropertyRange(<http://example.org/x#note> <http://purl.obolibrary.org/obo/T_2>)
 * DLSafeRule(Annotation(<http://example.org/x#note> "built in")  Body(ClassAtom(ObjectUnionOf(<http://purl.obolibrary.org/obo/T_1> <http://purl.obolibrary.org/obo/T_2>) Variable(<urn:swrl:var#x>)) DataRangeAtom(xsd:integer Variable(<urn:swrl:var#v>)) BuiltInAtom(<http://www.w3.org/2003/11/swrlb#greaterThan> Variable(<urn:swrl:var#v>) "1"^^xsd:integer )) Head(ObjectPropertyAtom(ObjectInverseOf(<http://purl.obolibrary.org/obo/R_1>) Variable(<urn:swrl:var#x>) Variable(<urn:swrl:var#x>))) )
 * DataPropertyAssertion(Annotation(<http://example.org/x#note> "value") <http://purl.obolibrary.org/obo/D_1> <http://purl.obolibrary.org/obo/I_1> "true"^^xsd:boolean)
 * DataPropertyRange(Annotation(<http://example.org/x#note> "range") <http://purl.obolibrary.org/obo/D_2> DataUnionOf(xsd:integer DataRangeRestriction(xsd:string facetRestriction(pattern "a b")) ))
 * DatatypeDefinition(Annotation(<http://example.org/x#note> "defined") <http://example.org/x#kind> DataOneOf("(quoted) \"text\"" "1"^^xsd:integer "x"^^<http://example.org/x#kind> ))
 * DifferentIndividuals(Annotation(<http://example.org/x#note> "two") <http://purl.obolibrary.org/obo/I_1> <http://purl.obolibrary.org/obo/I_2> )
 * DisjointClasses(Annotation(<http://example.org/x#note> "apart") <http://purl.obolibrary.org/obo/T_1> <http://purl.obolibrary.org/obo/T_3>)
 * DisjointClasses(Annotation(<http://example.org/x#note> "nested") <http://purl.obolibrary.org/obo/T_1> ObjectIntersectionOf(<http://purl.obolibrary.org/obo/T_2> ObjectUnionOf(<http://purl.obolibrary.org/obo/T_3> ObjectSomeValuesFrom(<http://purl.obolibrary.org/obo/R_1> <http://purl.obolibrary.org/obo/T_4>)) DataSomeValuesFrom(<http://purl.obolibrary.org/obo/D_1> DataComplementOf(xsd:string))))
 * DisjointDataProperties(Annotation(<http://example.org/x#note> "other") <http://purl.obolibrary.org/obo/D_1> <http://purl.obolibrary.org/obo/D_2> <http://purl.obolibrary.org/obo/D_3> )
 * DisjointObjectProperties(Annotation(<http://example.org/x#note> "three") <http://purl.obolibrary.org/obo/R_1> <http://purl.obolibrary.org/obo/R_2> <http://purl.obolibrary.org/obo/R_3> )
 * EquivalentDataProperties(Annotation(<http://example.org/x#note> "same") <http://purl.obolibrary.org/obo/D_1> <http://purl.obolibrary.org/obo/D_2> )
 * EquivalentObjectProperties(Annotation(<http://example.org/x#note> "same") <http://purl.obolibrary.org/obo/R_1> <http://purl.obolibrary.org/obo/R_2> ObjectInverseOf(<http://purl.obolibrary.org/obo/R_3>) )
 * FunctionalDataProperty(Annotation(<http://example.org/x#note> "one") <http://purl.obolibrary.org/obo/D_1>)
 * FunctionalObjectProperty ObjectInverseOf(<http://purl.obolibrary.org/obo/R_1>)
 * HasKey(Annotation(<http://example.org/x#note> "key") <http://purl.obolibrary.org/obo/T_4> (ObjectInverseOf(<http://purl.obolibrary.org/obo/R_1>) ) (<http://purl.obolibrary.org/obo/D_1> ))
 * NegativeDataPropertyAssertion(Annotation(<http://example.org/x#note> "no value") <http://purl.obolibrary.org/obo/D_1> <http://purl.obolibrary.org/obo/I_1> "0.5"^^xsd:decimal)
 * ObjectInverseOf(<http://purl.obolibrary.org/obo/R_1>) Domain [the fourth](../../T/_4/T_4.md)
 * SameIndividual(Annotation(<http://example.org/x#note> "one") <http://purl.obolibrary.org/obo/I_1> <http://purl.obolibrary.org/obo/I_2> _:genid2147483650 )
 * SubAnnotationPropertyOf(<http://example.org/x#note> <http://example.org/x#remark>)
 * SubAnnotationPropertyOf(<http://example.org/x#note> <http://www.w3.org/2004/02/skos/core#note>)
 * SubAnnotationPropertyOf(Annotation(<http://example.org/x#note> "why") <http://example.org/x#remark> rdfs:comment)
 * SubObjectPropertyOf(Annotation(<http://example.org/x#note> "chain") ObjectPropertyChain( <http://purl.obolibrary.org/obo/R_1> <http://purl.obolibrary.org/obo/R_2> <http://purl.obolibrary.org/obo/R_3> ) <http://purl.obolibrary.org/obo/R_1>)
 * SubObjectPropertyOf(Annotation(<http://example.org/x#note> "inverse chain") ObjectPropertyChain( ObjectInverseOf(<http://purl.obolibrary.org/obo/R_1>) <http://purl.obolibrary.org/obo/R_2> ) <http://purl.obolibrary.org/obo/R_3>)
 * [relates to](../../R/_1/R_1.md) InverseOf [R_3](../../R/_3/R_3.md)
 * [term one](../../T/_1/T_1.md) SubClassOf [T_3](../../T/_3/T_3.md)
 * [the fourth](../../T/_4/T_4.md) == ObjectComplementOf(<http://purl.obolibrary.org/obo/T_3>) == ObjectHasSelf(<http://purl.obolibrary.org/obo/R_2>)
 * [the fourth](../../T/_4/T_4.md) SubClassOf [owl-Nothing](../../ng/owl-Nothing.md)
 * [the fourth](../../T/_4/T_4.md) SubClassOf [term two](../../T/_2/T_2.md)
 * http://purl.obolibrary.org/obo/T_1 [note](../../te/x-note.md) 5
 * http://purl.obolibrary.org/obo/T_1 [note](../../te/x-note.md) _:genid2147483648
 * http://purl.obolibrary.org/obo/T_1 [note](../../te/x-note.md) http://purl.obolibrary.org/obo/T_2

## External Comments

