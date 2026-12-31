"""up-pattern-row.py TREE: a row in a curated pattern table"""
import sys
with open(sys.argv[1] + "/src/patterns/data/default/abnormalAnatomicalEntity.tsv", "a") as f:
    f.write("http://purl.obolibrary.org/obo/UBERON_0000948\thttp://purl.obolibrary.org/obo/UPHENO_9999002\n")
