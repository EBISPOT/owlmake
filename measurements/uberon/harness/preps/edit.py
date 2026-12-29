p="src/ontology/uberon-edit.obo"; s=open(p,encoding="utf-8").read()
new='''[Term]
id: UBERON:8999991
name: measured test organ
def: "An organ that a measurement of the build added." [PMID:1234567]
is_a: UBERON:0000062 ! organ
intersection_of: UBERON:0000062 ! organ
intersection_of: part_of UBERON:0000033 ! head
relationship: dc-contributor https://orcid.org/0000-0002-6095-8718

'''
i=s.index("[Typedef]"); s=s[:i]+new+s[i:]
s=s.replace("id: UBERON:0002107\nname: liver\n","id: UBERON:0002107\nname: liver\ncomment: Changed for a measurement.\n",1)
open(p,"w",encoding="utf-8").write(s)
