python3 /home/user/uberon-work/preps/edit.py; printf '\n' > /dev/null; sed -i 's/^is_a: UBERON:0000062 ! organ$/is_a: UBERON:0000062 ! obsolete organ/;' src/ontology/uberon-edit.obo; git diff --stat
