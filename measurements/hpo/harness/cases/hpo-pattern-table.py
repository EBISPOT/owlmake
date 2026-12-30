"""hpo-pattern-table.py TREE: a new table in the default pipeline for a pattern the repository has, and a row in the table that is there."""
import sys
t = sys.argv[1] + "/src/patterns/data/default/"
with open(t + "abnormalLengthOfAnatomicalEntity.tsv", "w") as f:
    f.write("defined_class\tdefined_class_label\tanatomical_entity\tanatomical_entity_label\n")
    f.write("HP:9999002\tAbnormal length of the femur, measured\tUBERON:0000981\tfemur\nHP:9999003\tAbnormal length of the tibia, measured\tUBERON:0000979\ttibia\n")
with open(t + "fracturedAnatomicalEntity.tsv", "a", newline="") as f:
    f.write("HP:9999004\tPATO:0040034\tfractured\tUBERON:0000979\ttibia\t\r\n")
