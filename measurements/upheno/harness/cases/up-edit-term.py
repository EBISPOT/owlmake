"""up-edit-term.py TREE: a term in the edit file, as Protege writes one"""
import sys
p = sys.argv[1] + "/src/ontology/upheno-edit.owl"; s = open(p, encoding="utf-8").read(); U = "http://purl.obolibrary.org/obo/UPHENO_"
d = f"Declaration(Class(<{U}0078623>))\n"; assert s.count(d) == 1
s = s.replace(d, d + f"Declaration(Class(<{U}9999001>))\n")
b = f'''# Class: <{U}9999001> (measured phenotype)

AnnotationAssertion(<http://purl.obolibrary.org/obo/IAO_0000115> <{U}9999001> "A phenotype added to measure a build \\"as curated\\".")
AnnotationAssertion(rdfs:label <{U}9999001> "measured phenotype")
SubClassOf(<{U}9999001> <{U}0001001>)

'''
a = f"# Class: <{U}0078623> (glycosylation phenotype)\n"; assert s.count(a) == 1
open(p, "w", encoding="utf-8").write(s.replace(a, b + a))
