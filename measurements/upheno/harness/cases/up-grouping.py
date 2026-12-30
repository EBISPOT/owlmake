"""up-grouping.py TREE: a grouping class in the template curators edit"""
import sys
with open(sys.argv[1] + "/src/templates/upheno-ssspo-groupings-no-eq.tsv", "a") as f:
    f.write("UPHENO:7999999\tmeasured grouping (phenotype grouping)\tUPHENO:0001001\t\tAdded to measure a build.\n")
