"""up-obsolete.py TREE: one more obsolete class in the template"""
import sys
p = sys.argv[1] + "/src/templates/obsolete.tsv"
s = open(p).read(); s += "" if s.endswith("\n") else "\n"
row = s.rstrip("\n").split("\n")[-1].split("\t")
row[0] = "UPHENO:0099999"
open(p, "w").write(s + "\t".join(row) + "\n")
