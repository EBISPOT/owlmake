mkdir -p tmp
printf 'Mondo ID\tLabel\tparent class\texact synonym\txref synonym\tDefinition\tDefinition Xref\txref\tsource\nID\tLABEL\tSC %%\tA oboInOwl:hasExactSynonym\t>A oboInOwl:hasDbXref\tA IAO:0000115\t>A oboInOwl:hasDbXref SPLIT=|\tA oboInOwl:hasDbXref\t>A oboInOwl:source\nMONDO:0799998\tmeasured disease\tMONDO:0000001\tdisease of a measurement\tPMID:1234567\tA disease made up to measure a build.\tPMID:1234567|PMID:7654321\tDOID:4\tMONDO:relatedTo\n' > tmp/merge_template.tsv
cp tmp/merge_template.tsv modules/measured_template.tsv
