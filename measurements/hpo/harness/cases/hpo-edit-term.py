"""hpo-edit-term.py TREE: add a term as HPO's curators do (Protégé's blocks): declaration, definition, synonyms, logical definition; and change a label."""
import sys
p = sys.argv[1] + "/src/ontology/hp-edit.owl"
s = open(p, encoding="utf-8").read()
I, O, H = "http://purl.obolibrary.org/obo/", "http://www.geneontology.org/formats/oboInOwl#", "http://purl.obolibrary.org/obo/HP_"
d = f"Declaration(Class(<{H}0001250>))\n"
assert s.count(d) == 1
s = s.replace(d, d + f"Declaration(Class(<{H}9999001>))\n")
b = f"""# Class: <{H}9999001> (Measured fracture of the femur)

AnnotationAssertion(Annotation(<{O}hasDbXref> "PMID:1234567") <{I}IAO_0000115> <{H}9999001> "A fracture of the femur, added to measure a build \\"as curated\\".")
AnnotationAssertion(<http://purl.org/dc/terms/contributor> <{H}9999001> <https://orcid.org/0000-0002-0736-9199>)
AnnotationAssertion(<{O}created_by> <{H}9999001> "peter")
AnnotationAssertion(<{O}creation_date> <{H}9999001> "2026-12-29T00:00:00Z")
AnnotationAssertion(Annotation(<{O}hasSynonymType> <{I}hp#layperson>) <{O}hasExactSynonym> <{H}9999001> "Broken thighbone, measured")
AnnotationAssertion(<{O}hasRelatedSynonym> <{H}9999001> "Fémur cassé, mesuré")
AnnotationAssertion(<{O}hasOBONamespace> <{H}9999001> "human_phenotype")
AnnotationAssertion(<{O}id> <{H}9999001> "HP:9999001")
AnnotationAssertion(rdfs:label <{H}9999001> "Measured fracture of the femur")
EquivalentClasses(<{H}9999001> ObjectSomeValuesFrom(<{I}BFO_0000051> ObjectIntersectionOf(<{I}PATO_0040034> ObjectSomeValuesFrom(<{I}RO_0000052> <{I}UBERON_0000981>) ObjectSomeValuesFrom(<{I}RO_0002573> <{I}PATO_0000460>))))
SubClassOf(<{H}9999001> <{H}0001250>)

"""
a = f"# Class: <{H}0001250> (Seizure)\n"
assert s.count(a) == 1
s = s.replace(a, b + a)
open(p, "w", encoding="utf-8").write(s)
