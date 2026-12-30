"""up-mapping.py TREE: a mapping of the manual set"""
import sys
p = sys.argv[1] + "/src/mappings/upheno-species-independent-manual.sssom.tsv"
s = open(p).read(); s += "" if s.endswith("\n") else "\n"
open(p, "w").write(s + "HP:0001250\t\tsemapv:crossSpeciesExactMatch\tUPHENO:0001001\tphenotypic feature\tsemapv:ManualMappingCuration\n")
