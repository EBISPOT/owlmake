# Small ODK repositories, built both ways

Measured on 2026-12-30 (UTC). Of the 85 ODK repositories of the OBO Foundry that
`odk-repositories.md` lists, 47 are on ODK 1.6, 1.6.1 or 1.7. Seven of those had been
built and compared before (HPO, UBERON, DRON, CL, OBA, uPheno, RO), which leaves **40**.
They are taken by the size of their edit file and imports, smallest first
(`small-odk/results/survey.tsv`, with the commits in `commits.tsv`). **29 of the 40** are here:
the first 30 in that order but for FlyBase's anatomy ontology (FBbt), which is the 28th and
is still to come.

## How

- One checkout of each repository, whose files all carry one time. Every line starts from
  it, on an overlay, so nothing one line writes is there for the next.
- The reference is `make` in the image the repository's Makefile is stamped with
  (`obolibrary/odkfull` v1.6, v1.6.1 or v1.7), run twice.
- owlmake wrote its plan in a bare `ubuntu:24.04`. Then the `Makefile`, the
  `<id>.Makefile`, the `<id>-odk.yaml`, `run.sh` and `run.bat` were taken out of the tree,
  and `om make` ran the same lines in that image. The three FlyBase repositories and
  OMRSE had the Python libraries of the ODK 1.6.1 image as well, which their own scripts import;
  no program of the ODK's is in either image.
- Both sides got the same downloads from one cache.
- The lines are those of the repository's workflows as they stand, and
  `make prepare_release IMP=false PAT=false MIR=false` where they build no release. Where
  the imports are small, `make refresh-imports` too.
- Every file either side wrote is compared byte for byte. A file neither side wrote is in
  no count. ROBOT's plugin jars, which make alone writes, are not counted either
  (88 of them over all lines).
- Every row of owlmake's is of one binary, `f69acd1554f4…`, built from `e0705799`.
- Other builds ran beside each of these, so the times are rough.

## Result

| Repository | Line | Files, ODK / owlmake | Same bytes | By chance | A time | owlmake's | Exit, ODK / owlmake | ODK | owlmake |
|---|---|---|---|---|---|---|---|---|---|
| information-artifact-ontology/ontology-metadata 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 9 | 0 | 0 | 0 | 0 / 0 | 52 s, 0.2 GB | 1 s, 0.0 GB |
| information-artifact-ontology/ontology-metadata 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 13 / 13 | 13 | 0 | 0 | 0 | 0 / 0 | 68 s, 0.2 GB | 1 s, 0.1 GB |
| cmungall/rex 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 70 s, 0.2 GB | 1 s, 0.1 GB |
| cmungall/rex 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 14 | 1 | 0 | 0 | 0 / 0 | 97 s, 0.3 GB | 1 s, 0.1 GB |
| cmungall/fix 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 53 s, 0.3 GB | 1 s, 0.1 GB |
| cmungall/fix 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 14 | 1 | 0 | 0 | 0 / 0 | 92 s, 0.3 GB | 2 s, 0.1 GB |
| FlyBase/drosophila-developmental-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 4 | 0 | 3 | 0 | 0 / 0 | 170 s, 3.4 GB | 1 s, 0.1 GB |
| FlyBase/drosophila-developmental-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 31 / 31 | 10 | 2 | 19 | 0 | 0 / 0 | 539 s, 3.3 GB | 5 s, 0.2 GB |
| FlyBase/drosophila-developmental-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 12 / 12 | 11 | 1 | 0 | 0 | 0 / 0 | 313 s, 3.5 GB | 49 s, 1.0 GB |
| obophenotype/adult-mouse-anatomy-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 85 s, 0.6 GB | 3 s, 0.1 GB |
| obophenotype/adult-mouse-anatomy-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 14 | 1 | 0 | 0 | 0 / 0 | 114 s, 0.5 GB | 4 s, 0.1 GB |
| bio-ontology-research-group/unit-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 98 s, 0.3 GB | 1 s, 0.1 GB |
| bio-ontology-research-group/unit-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 18 / 18 | 17 | 1 | 0 | 0 | 0 / 0 | 145 s, 0.3 GB | 1 s, 0.1 GB |
| bio-ontology-research-group/unit-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 7 | 1 | 0 | 0 | 0 / 0 | 84 s, 0.7 GB | 4 s, 0.3 GB |
| BioComputingUP/idpo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 8 | 1 | 0 | 0 | 0 / 0 | 24 s, 0.2 GB | 0 s, 0.1 GB |
| BioComputingUP/idpo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 27 / 27 | 23 | 4 | 0 | 0 | 0 / 0 | 75 s, 0.2 GB | 1 s, 0.1 GB |
| obophenotype/biological-spatial-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 6 / 6 | 6 | 0 | 0 | 0 | 0 / 0 | 59 s, 0.2 GB | 1 s, 0.1 GB |
| obophenotype/biological-spatial-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 19 / 19 | 19 | 0 | 0 | 0 | 0 / 0 | 93 s, 0.2 GB | 2 s, 0.1 GB |
| obophenotype/biological-spatial-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 12 / 12 | 8 | 2 | 2 | 0 | 0 / 0 | 39 s, 0.2 GB | 12 s, 0.1 GB |
| semanticchemistry/semanticchemistry 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 5 / 5 | 4 | 1 | 0 | 0 | 2 / 2 | 40 s, 0.3 GB | 1 s, 0.1 GB |
| semanticchemistry/semanticchemistry 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 5 / 5 | 4 | 1 | 0 | 0 | 2 / 2 | 42 s, 0.3 GB | 1 s, 0.1 GB |
| OGMS/ogms 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 9 | 0 | 0 | 0 | 0 / 0 | 133 s, 0.3 GB | 2 s, 0.1 GB |
| OGMS/ogms 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 19 / 19 | 17 | 2 | 0 | 0 | 0 / 0 | 176 s, 0.3 GB | 2 s, 0.1 GB |
| OGMS/ogms 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 38 / 38 | 38 | 0 | 0 | 0 | 0 / 0 | 224 s, 2.1 GB | 28 s, 1.0 GB |
| foundingGIDE/fbbi 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 6 / 6 | 6 | 0 | 0 | 0 | 0 / 0 | 31 s, 0.2 GB | 1 s, 0.1 GB |
| foundingGIDE/fbbi 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 17 / 17 | 17 | 0 | 0 | 0 | 0 / 0 | 54 s, 0.2 GB | 2 s, 0.1 GB |
| foundingGIDE/fbbi 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 19 / 19 | 13 | 2 | 4 | 0 | 0 / 0 | 91 s, 0.2 GB | 18 s, 0.1 GB |
| mcwdsi/OMRSE 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 8 | 0 | 0 | 0 | 0 / 0 | 77 s, 0.3 GB | 2 s, 0.1 GB |
| mcwdsi/OMRSE 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 22 / 22 | 21 | 1 | 0 | 0 | 0 / 0 | 95 s, 0.2 GB | 3 s, 0.1 GB |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' IMP=false PAT=false MIR=false test` | 8 / 8 | 8 | 0 | 0 | 0 | 0 / 0 | 171 s, 0.9 GB | 3 s, 0.2 GB |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release_fast` | 19 / 24 | 17 | 2 | 0 | 0 | 0 / 0 | 106 s, 0.8 GB | 5 s, 0.2 GB |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' metadata_release_test` | 0 / 0 | 0 | 0 | 0 | 0 | 0 / 0 | 7 s, 0.2 GB | 1 s, 0.1 GB |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 24 / 24 | 23 | 1 | 0 | 0 | 0 / 0 | 212 s, 2.0 GB | 28 s, 1.0 GB |
| cerivs/zebrafish-anatomical-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 0 / 0 | 0 | 0 | 0 | 0 | 2 / 2 | 12 s, 0.1 GB | 0 s, 0.0 GB |
| cerivs/zebrafish-anatomical-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 0 / 0 | 0 | 0 | 0 | 0 | 2 / 2 | 13 s, 0.1 GB | 0 s, 0.0 GB |
| cerivs/zebrafish-anatomical-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 7 | 1 | 0 | 0 | 0 / 0 | 91 s, 0.5 GB | 2 s, 0.1 GB |
| obophenotype/c-elegans-development-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 6 | 1 | 0 | 0 | 0 / 0 | 80 s, 0.5 GB | 5 s, 0.1 GB |
| obophenotype/c-elegans-development-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 25 / 25 | 22 | 3 | 0 | 0 | 0 / 0 | 110 s, 0.8 GB | 10 s, 0.1 GB |
| obophenotype/c-elegans-development-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 5 | 3 | 0 | 0 | 0 / 0 | 43 s, 0.3 GB | 1 s, 0.1 GB |
| obophenotype/porifera-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 84 s, 0.3 GB | 2 s, 0.1 GB |
| obophenotype/porifera-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 11 | 4 | 0 | 0 | 0 / 0 | 157 s, 0.5 GB | 3 s, 0.1 GB |
| rsc-ontologies/rxno 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 7 | 2 | 0 | 0 | 0 / 0 | 107 s, 0.3 GB | 2 s, 0.1 GB |
| rsc-ontologies/rxno 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 20 / 20 | 15 | 5 | 0 | 0 | 0 / 0 | 128 s, 0.4 GB | 5 s, 0.1 GB |
| EBISPOT/hancestro 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 13 / 13 | 13 | 0 | 0 | 0 | 0 / 0 | 92 s, 0.3 GB | 2 s, 0.1 GB |
| EBISPOT/hancestro 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 25 / 25 | 24 | 1 | 0 | 0 | 0 / 0 | 177 s, 0.4 GB | 4 s, 0.1 GB |
| ApolloDev/apollo-sv 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 6 | 2 | 0 | 0 | 0 / 0 | 116 s, 0.3 GB | 3 s, 0.1 GB |
| ApolloDev/apollo-sv 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 13 | 2 | 0 | 0 | 0 / 0 | 171 s, 0.3 GB | 5 s, 0.1 GB |
| FlyBase/flybase-controlled-vocabulary 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 5 | 0 | 3 | 0 | 0 / 0 | 148 s, 0.5 GB | 4 s, 0.1 GB |
| FlyBase/flybase-controlled-vocabulary 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 35 / 35 | 14 | 4 | 17 | 0 | 0 / 0 | 349 s, 0.5 GB | 12 s, 0.2 GB |
| FlyBase/drosophila-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 4 | 0 | 3 | 0 | 0 / 0 | 137 s, 1.8 GB | 3 s, 0.1 GB |
| FlyBase/drosophila-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 27 / 27 | 7 | 4 | 16 | 0 | 0 / 0 | 292 s, 1.7 GB | 7 s, 0.1 GB |
| rsc-ontologies/rsc-cmo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 11 / 11 | 10 | 1 | 0 | 0 | 0 / 0 | 121 s, 1.0 GB | 6 s, 0.2 GB |
| rsc-ontologies/rsc-cmo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 23 / 23 | 20 | 3 | 0 | 0 | 0 / 0 | 174 s, 0.7 GB | 10 s, 0.2 GB |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 8 | 1 | 0 | 0 | 0 / 0 | 47 s, 0.3 GB | 2 s, 0.1 GB |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 19 / 19 | 15 | 4 | 0 | 0 | 0 / 0 | 86 s, 0.3 GB | 3 s, 0.1 GB |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release_fast` | 19 / 19 | 16 | 3 | 0 | 0 | 0 / 0 | 144 s, 0.3 GB | 3 s, 0.1 GB |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 16 / 16 | 15 | 1 | 0 | 0 | 0 / 0 | 59 s, 0.5 GB | 3 s, 0.2 GB |
| hymao/hao 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 99 s, 0.8 GB | 8 s, 0.2 GB |
| hymao/hao 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 13 | 2 | 0 | 0 | 0 / 0 | 79 s, 0.8 GB | 11 s, 0.2 GB |
| hymao/hao 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 5 / 5 | 4 | 1 | 0 | 0 | 0 / 0 | 60 s, 0.8 GB | 7 s, 0.3 GB |
| GenEpiO/genepio 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 10 / 10 | 10 | 0 | 0 | 0 | 0 / 0 | 149 s, 0.9 GB | 11 s, 0.3 GB |
| GenEpiO/genepio 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 14 / 14 | 12 | 2 | 0 | 0 | 0 / 0 | 253 s, 0.8 GB | 13 s, 0.3 GB |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 6 / 6 | 5 | 1 | 0 | 0 | 0 / 0 | 137 s, 1.1 GB | 10 s, 0.4 GB |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 66 / 66 | 55 | 11 | 0 | 0 | 0 / 0 | 255 s, 1.3 GB | 25 s, 0.5 GB |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make IMP=FALSE PAT=FALSE MIR=FALSE wbbt.owl` | 3 / 3 | 3 | 0 | 0 | 0 | 0 / 0 | 55 s, 0.7 GB | 3 s, 0.2 GB |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 4 | 3 | 1 | 0 | 0 / 0 | 42 s, 0.4 GB | 8 s, 0.2 GB |
| FoodOntology/foodon 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 16 / 16 | 14 | 2 | 0 | 0 | 0 / 0 | 331 s, 2.3 GB | 91 s, 0.7 GB |
| FoodOntology/foodon 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 20 / 20 | 15 | 5 | 0 | 0 | 0 / 0 | 359 s, 2.5 GB | 105 s, 0.7 GB |
| Multiomics-Analytics-Group/prefer_ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 6 | 3 | 0 | 0 | 0 / 0 | 185 s, 1.8 GB | 14 s, 0.3 GB |
| Multiomics-Analytics-Group/prefer_ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 22 / 22 | 17 | 5 | 0 | 0 | 0 / 0 | 331 s, 2.1 GB | 29 s, 0.5 GB |
| Multiomics-Analytics-Group/prefer_ontology 1.6 | `make IMP=FALSE PAT=FALSE MIR=FALSE prefer-base.owl` | 4 / 4 | 4 | 0 | 0 | 0 | 0 / 0 | 56 s, 1.6 GB | 4 s, 0.2 GB |
| insect-morphology/aism 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 6 | 1 | 0 | 0 | 0 / 0 | 216 s, 2.0 GB | 17 s, 0.6 GB |
| insect-morphology/aism 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 24 / 24 | 18 | 6 | 0 | 0 | 0 / 0 | 625 s, 2.9 GB | 39 s, 0.5 GB |

In all: 73 lines over 29 repositories, and 1,018 files that either side wrote. 833 are the same bytes, 112 differ by chance, 68 hold a time, 5 were written by owlmake alone with the bytes they had, and 0 differ because of owlmake.

## What differs by chance

Each of these is what make wrote in two ways itself, on the same input:

- The rows of a query with no `ORDER BY` (`edges.tsv`, `synonyms.tsv`, `xrefs.tsv`,
  `basic-report.tsv`, and the seed files `pre_seed.txt`, `ontologyterms.txt`,
  `simple_seed.txt.2.tmp`, `seed_aism_base.txt` and `fbcv_terms.txt`), the order of the
  values that a `GROUP_CONCAT` joins, and the numbers of unnamed nodes in them. A file is
  counted here only where make's two runs differ as well, and both sides have the same rows.
- The order of the edges in WBbt's OBO Graph files, and of two clauses of one term in
  Apollo-SV's `apollo_sv.obo` and `apollo_sv-full.obo`. Make's two runs differ there too.
- The name in a comment of functional syntax (`# Class: obo:X (name)`) for a term with
  several labels in what is imported. That is so of 22 terms, counted once for each
  repository, most often `oboInOwl:hasDbXref`. For 20 of them make's own runs gave each name
  that owlmake gives. The other two are AISM's, where make's runs gave one name each:
  of 12 more runs of the same ROBOT command over the same file, 6 gave "has cross-reference"
  and 6 "database_cross_reference", and 5 gave "only in taxon" and 7 "only_in_taxon".

"A time" is the time a mirror was downloaded (`*.info`), and the minute of the build that
the FlyBase ontologies state in `oboInOwl:date`.

## What was owlmake's, and is fixed

| Seen in | What was wrong | Test |
|---|---|---|
| OMRSE: `omrse-full.owl` | `relax --include-subclass-of true` gave a superclass it derives nodes of its own, where ROBOT's axiom holds the conjunct it came from. The numbers of all later nodes moved, and 23 SWRL rules came in another order. | `a_relaxed_superclass_is_one_node_with_the_conjunct_it_is_made_of` |
| OGMS: 3 `.obo` files | No `idspace:` line for a prefix whose namespace goes on from that of OWL, RDF, RDFS, XSD or XML | `a_namespace_that_goes_on_from_a_vocabulary_has_an_idspace` |
| PBPKO: 3 `.obo` files | 452 texts of `oboInOwl:hasSynonymType` were `property_value:` and not `has_synonym_type:` | `a_frame_has_the_clauses_of_every_tag_in_order` |
| found beside it | A class was written under its `oboInOwl:shorthand`, which is the id of a property alone | the same |
| Apollo-SV: 3 `.obo` files | Of two properties with one OBO id, the wrong one gave the name in a comment. Clauses of one intersection that differ in their qualifiers alone were in another order. | the same |
| PORO: 2 `.obo` files | Two classes with one OBO id were two `[Term]` frames | the same |
| GENO: 2 `.obo` files on each of 2 lines | `IAO_id` with the frame's own id was a `property_value:`, 46 times | the same |
| GENO: the same files | `--clean-obo` kept another of several definitions | `a_cleaned_document_keeps_the_first_text_in_the_natural_order` |
| HAO: `aism_import.owl` | Two axioms that differ in their annotations alone, with a structure that stands twice inside them, had two sets of nodes for one statement | `twin_axioms_with_a_repeated_structure_have_one_node` |
| FBcv and DPO: every release file | **Lost data.** `flybase:rewrite-def` dropped the annotations of each definition it writes: the references of 78 placeholder definitions in FBcv | `a_rewritten_definition_keeps_the_annotations_it_had` |
| AISM: 2 `.obo` files | A clause was written twice where a text is stated with and without a language or a datatype (`creation_date:`, and six more tags) | `a_frame_has_the_clauses_of_every_tag_in_order` |
| FoodOn: `components/food_materials.owl` and 3 release files | **A wrong class.** A template cell that names a label two classes have ("Myrica", of `FOODON_03414963` and of `NCBITaxon_3509`) was read as the other class than ROBOT takes. | `a_label_of_two_entities_names_the_last_of_them_in_a_template` |

The first of these fixes broke `hao.owl` and `aism.owl` until it was mended in the same
branch: running every repository again after each change is what showed it.

The fixtures of the tests are recorded from ROBOT, by the script that each test names.

## What was looked at and is no fault of owlmake's

- ZFA's `test` and `prepare_release` lines stop on both sides at its own ID ranges, two of
  which overlap.
- CHEMINF's `test` and `prepare_release` lines stop on both sides at the same file: with
  `MIR=false`, `imports/bfo_import.owl` needs `mirror/bfo.owl`, which a clean checkout has
  not. `make prepare_release` with the switches as they are was run as well.
- `rsync` leaves a copy of the same size and time as it is, and owlmake copies it. PBPKO's
  five imports are therefore written on owlmake's side alone, with the same bytes: every
  file of the checkout has one time here.
- `Konclude -h`, which the ODK 1.6.1 image runs to print a version, sometimes never ends.
  The harness stops it after 15 seconds.

## Not measured

- The other 11 repositories of the 40: FBbt, ECTO, VBO, WBPhenotype, PHIPO, ECOCORE, FYPO,
  MP, MAxO, ZP and PATO.
- A release with its imports made again (`prepare_release` with the switches on), but for
  CHEMINF; `make refresh-imports` where a repository imports ChEBI, NCBITaxon, PRO or the
  like; the DOSDP pipelines (`PAT=true`).
- Any line that publishes, and any target that no workflow and no release runs.
- The standard output of a line is not compared.

## The files

- `small-odk/results/runs.tsv`: each run, with its line, exit status, seconds, peak memory
  and, for owlmake, the first 12 digits of the binary's SHA-256.
- `small-odk/results/<repository>/<case>.tsv`: every file either side wrote in that line,
  with its size and SHA-256 on each side, and the reference's second one where they differ.
- `small-odk/harness`: `bin/run.sh` runs one line on one side, `ref.sh` and `catchup.sh`
  all of them, `prep.sh` writes the plan and takes the Makefiles out, `compare.py` and
  `table.py` make the tables, `why.py` shows how two copies of a file differ, and `proxy/`
  is the cache. The scripts are as they were run: they name the folders of the machine
  they ran on, and the images need that machine's proxy certificate as `ca.crt`.
