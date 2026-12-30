"""up-override.py TREE: another label for a filler of the patterns"""
import sys
with open(sys.argv[1] + "/src/templates/dosdp-label-overrides.tsv", "a") as f:
    f.write("GO:0005737\tcell cytoplasm\tcytoplasm\thttps://github.com/obophenotype/upheno/issues/972\n")
