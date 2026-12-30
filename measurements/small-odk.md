# Small ODK repositories, built both ways

Measured on 2026-12-30 (UTC). Of the 85 ODK repositories of the OBO Foundry that
`odk-repositories.md` lists, 47 are on ODK 1.6, 1.6.1 or 1.7. Seven of those had been
built and compared before (HPO, UBERON, DRON, CL, OBA, uPheno, RO), which leaves **40**.
They were taken by the size of their edit file and imports, smallest first
(`small-odk/results/survey.tsv`, with the commits in `commits.tsv`). **39 of the 40** are here.
The other one is FlyBase's anatomy ontology (FBbt). Where these were built, make itself
stops on each of its three lines: `tmp/FBgn_template.tsv` is asked of FlyBase's PostgreSQL
server (`chado.flybase.org:5432`), which cannot be reached from there. Three of the seven,
RO, CL and OBA, were built again, since owlmake has changed under them.

## How

- One checkout of each repository, whose files all carry one time. Every line starts from
  it, on an overlay, so nothing one line writes is there for the next.
- The reference is `make` in the image the repository's Makefile is stamped with
  (`obolibrary/odkfull` v1.6, v1.6.1 or v1.7), run twice. For the last repositories the
  second run was left out where owlmake had written every file as the first did.
- owlmake wrote its plan in a bare `ubuntu:24.04`. Then the `Makefile`, the
  `<id>.Makefile`, the `<id>-odk.yaml`, `run.sh` and `run.bat` were taken out of the tree,
  and `om make` ran the same lines in that image. Three FlyBase repositories, OMRSE, VBO
  and ZP had the Python libraries of the ODK 1.6.1 image as well, which their own scripts
  import; no program of the ODK's is in either image.
- Both sides got the same downloads from one cache.
- The lines are those of the repository's workflows as they stand, and
  `make prepare_release IMP=false PAT=false MIR=false` where they build no release. Where the
  imports are small, `make refresh-imports` too, and for five repositories a release that
  makes its imports again (`make prepare_release`). For the repositories with DOSDP patterns,
  a release with the pattern pipelines on (`make prepare_release IMP=false MIR=false`).
- Every file either side wrote is compared byte for byte. A file neither side wrote is in
  no count. ROBOT's plugin jars, which make alone writes, are not counted either
  (149 of them over all lines).
- The last column of the tables is the commit of this branch that owlmake was built from.
  Each binary was built once, with `cargo build --profile fast`, and `runs.tsv` has the first
  12 digits of its SHA-256 for each run:

  | Commit | Binary | dev it holds | Rows |
  |---|---|---|---|
  | `e0705799` | `f69acd1554f4…` | `5f38df3a` | 7 |
  | `dc31f4a7` | `ce0858163a86…` | `346269d4` | 3 |
  | `bf8e87ae` | `5dea1ca7f6b9…` | `a27a9d55` | 1 |
  | `bbad7810` | `2e6d576e596a…` | `a27a9d55` | 3 |
  | `854367f6` | `a822926aff84…` | `a27a9d55` | 1 |
  | `3c7d4308` | `55739ba06d91…` | `1d1ca487` | 5 |
  | `302f51d6` | `bb0df8403a57…` | `d8a59aa0` | 48 |
  | `68667692` | `492d59868c3d…` | `322e026e` | 57 |

- Other builds ran beside each of these, so the times are rough.

## Result

| Repository | Line | Files, ODK / owlmake | Same bytes | By chance | A time | owlmake's | Exit, ODK / owlmake | ODK | owlmake | owlmake at |
|---|---|---|---|---|---|---|---|---|---|---|
| information-artifact-ontology/ontology-metadata 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 9 | 0 | 0 | 0 | 0 / 0 | 52 s, 0.2 GB | 1 s, 0.0 GB | `e0705799` |
| information-artifact-ontology/ontology-metadata 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 13 / 13 | 13 | 0 | 0 | 0 | 0 / 0 | 68 s, 0.2 GB | 1 s, 0.1 GB | `e0705799` |
| cmungall/rex 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 70 s, 0.2 GB | 1 s, 0.1 GB | `302f51d6` |
| cmungall/rex 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 14 | 1 | 0 | 0 | 0 / 0 | 97 s, 0.3 GB | 2 s, 0.1 GB | `302f51d6` |
| cmungall/fix 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 53 s, 0.3 GB | 2 s, 0.1 GB | `68667692` |
| cmungall/fix 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 14 | 1 | 0 | 0 | 0 / 0 | 92 s, 0.3 GB | 2 s, 0.1 GB | `68667692` |
| FlyBase/drosophila-developmental-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 4 | 0 | 3 | 0 | 0 / 0 | 61 s, 2.3 GB | 1 s, 0.1 GB | `68667692` |
| FlyBase/drosophila-developmental-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 31 / 31 | 9 | 3 | 19 | 0 | 0 / 0 | 132 s, 2.5 GB | 6 s, 0.2 GB | `68667692` |
| FlyBase/drosophila-developmental-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 12 / 12 | 11 | 1 | 0 | 0 | 0 / 0 | 313 s, 3.5 GB | 45 s, 0.8 GB | `68667692` |
| FlyBase/drosophila-developmental-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release` | 41 / 41 | 18 | 4 | 19 | 0 | 0 / 0 | 714 s, 3.4 GB | 51 s, 0.8 GB | `68667692` |
| obophenotype/adult-mouse-anatomy-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 85 s, 0.6 GB | 3 s, 0.1 GB | `302f51d6` |
| obophenotype/adult-mouse-anatomy-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 14 | 1 | 0 | 0 | 0 / 0 | 114 s, 0.5 GB | 5 s, 0.1 GB | `302f51d6` |
| bio-ontology-research-group/unit-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 98 s, 0.3 GB | 1 s, 0.1 GB | `302f51d6` |
| bio-ontology-research-group/unit-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 18 / 18 | 17 | 1 | 0 | 0 | 0 / 0 | 145 s, 0.3 GB | 1 s, 0.1 GB | `302f51d6` |
| bio-ontology-research-group/unit-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 7 | 1 | 0 | 0 | 0 / 0 | 84 s, 0.7 GB | 4 s, 0.2 GB | `302f51d6` |
| BioComputingUP/idpo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 8 | 1 | 0 | 0 | 0 / 0 | 24 s, 0.2 GB | 1 s, 0.0 GB | `68667692` |
| BioComputingUP/idpo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 27 / 27 | 23 | 4 | 0 | 0 | 0 / 0 | 75 s, 0.2 GB | 2 s, 0.1 GB | `68667692` |
| obophenotype/biological-spatial-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 6 / 6 | 6 | 0 | 0 | 0 | 0 / 0 | 59 s, 0.2 GB | 1 s, 0.1 GB | `68667692` |
| obophenotype/biological-spatial-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 19 / 19 | 19 | 0 | 0 | 0 | 0 / 0 | 93 s, 0.2 GB | 1 s, 0.1 GB | `68667692` |
| obophenotype/biological-spatial-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 12 / 12 | 9 | 1 | 2 | 0 | 0 / 0 | 32 s, 0.2 GB | 14 s, 0.1 GB | `68667692` |
| semanticchemistry/semanticchemistry 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 5 / 5 | 4 | 1 | 0 | 0 | 2 / 2 | 40 s, 0.3 GB | 1 s, 0.1 GB | `302f51d6` |
| semanticchemistry/semanticchemistry 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 5 / 5 | 4 | 1 | 0 | 0 | 2 / 2 | 42 s, 0.3 GB | 1 s, 0.1 GB | `302f51d6` |
| OGMS/ogms 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 9 | 0 | 0 | 0 | 0 / 0 | 133 s, 0.3 GB | 2 s, 0.1 GB | `e0705799` |
| OGMS/ogms 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 19 / 19 | 17 | 2 | 0 | 0 | 0 / 0 | 176 s, 0.3 GB | 2 s, 0.1 GB | `e0705799` |
| OGMS/ogms 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 38 / 38 | 38 | 0 | 0 | 0 | 0 / 0 | 224 s, 2.1 GB | 28 s, 1.0 GB | `e0705799` |
| OGMS/ogms 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release` | 55 / 55 | 53 | 2 | 0 | 0 | 0 / 0 | 335 s, 2.1 GB | 41 s, 0.7 GB | `bf8e87ae` |
| foundingGIDE/fbbi 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 6 / 6 | 6 | 0 | 0 | 0 | 0 / 0 | 31 s, 0.2 GB | 2 s, 0.1 GB | `68667692` |
| foundingGIDE/fbbi 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 17 / 17 | 17 | 0 | 0 | 0 | 0 / 0 | 54 s, 0.2 GB | 3 s, 0.1 GB | `68667692` |
| foundingGIDE/fbbi 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 19 / 19 | 12 | 3 | 4 | 0 | 0 / 0 | 35 s, 0.1 GB | 19 s, 0.1 GB | `68667692` |
| mcwdsi/OMRSE 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 8 | 0 | 0 | 0 | 0 / 0 | 77 s, 0.3 GB | 3 s, 0.1 GB | `302f51d6` |
| mcwdsi/OMRSE 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 22 / 22 | 21 | 1 | 0 | 0 | 0 / 0 | 95 s, 0.2 GB | 5 s, 0.1 GB | `302f51d6` |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' IMP=false PAT=false MIR=false test` | 8 / 8 | 8 | 0 | 0 | 0 | 0 / 0 | 171 s, 0.9 GB | 3 s, 0.1 GB | `302f51d6` |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release_fast` | 19 / 24 | 17 | 2 | 0 | 0 | 0 / 0 | 106 s, 0.8 GB | 5 s, 0.2 GB | `302f51d6` |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' metadata_release_test` | 0 / 0 | 0 | 0 | 0 | 0 | 0 / 0 | 7 s, 0.2 GB | 0 s, 0.1 GB | `302f51d6` |
| InSilicoVida-Research-Lab/pbpko 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 24 / 24 | 23 | 1 | 0 | 0 | 0 / 0 | 212 s, 2.0 GB | 19 s, 0.8 GB | `302f51d6` |
| cerivs/zebrafish-anatomical-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 0 / 0 | 0 | 0 | 0 | 0 | 2 / 2 | 12 s, 0.1 GB | 0 s, 0.0 GB | `302f51d6` |
| cerivs/zebrafish-anatomical-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 0 / 0 | 0 | 0 | 0 | 0 | 2 / 2 | 13 s, 0.1 GB | 0 s, 0.0 GB | `302f51d6` |
| cerivs/zebrafish-anatomical-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 7 | 1 | 0 | 0 | 0 / 0 | 91 s, 0.5 GB | 2 s, 0.1 GB | `302f51d6` |
| obophenotype/c-elegans-development-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 6 | 1 | 0 | 0 | 0 / 0 | 80 s, 0.5 GB | 5 s, 0.1 GB | `68667692` |
| obophenotype/c-elegans-development-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 25 / 25 | 22 | 3 | 0 | 0 | 0 / 0 | 110 s, 0.8 GB | 10 s, 0.1 GB | `68667692` |
| obophenotype/c-elegans-development-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 5 | 3 | 0 | 0 | 0 / 0 | 43 s, 0.3 GB | 1 s, 0.1 GB | `68667692` |
| obophenotype/c-elegans-development-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release` | 31 / 31 | 28 | 3 | 0 | 0 | 0 / 0 | 203 s, 0.7 GB | 12 s, 0.1 GB | `68667692` |
| obophenotype/porifera-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 84 s, 0.3 GB | 2 s, 0.1 GB | `302f51d6` |
| obophenotype/porifera-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 11 | 4 | 0 | 0 | 0 / 0 | 157 s, 0.5 GB | 3 s, 0.1 GB | `302f51d6` |
| rsc-ontologies/rxno 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 7 | 2 | 0 | 0 | 0 / 0 | 107 s, 0.3 GB | 3 s, 0.1 GB | `302f51d6` |
| rsc-ontologies/rxno 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 20 / 20 | 15 | 5 | 0 | 0 | 0 / 0 | 128 s, 0.4 GB | 4 s, 0.1 GB | `302f51d6` |
| EBISPOT/hancestro 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 13 / 13 | 13 | 0 | 0 | 0 | 0 / 0 | 92 s, 0.3 GB | 3 s, 0.1 GB | `68667692` |
| EBISPOT/hancestro 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 25 / 25 | 24 | 1 | 0 | 0 | 0 / 0 | 177 s, 0.4 GB | 4 s, 0.1 GB | `68667692` |
| EBISPOT/hancestro 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 26 / 26 | 25 | 1 | 0 | 0 | 0 / 0 | 66 s, 0.8 GB | 6 s, 0.2 GB | `68667692` |
| EBISPOT/hancestro 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release` | 43 / 43 | 40 | 3 | 0 | 0 | 0 / 0 | 300 s, 0.9 GB | 8 s, 0.2 GB | `68667692` |
| ApolloDev/apollo-sv 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 6 | 2 | 0 | 0 | 0 / 0 | 116 s, 0.3 GB | 4 s, 0.1 GB | `302f51d6` |
| ApolloDev/apollo-sv 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 13 | 2 | 0 | 0 | 0 / 0 | 171 s, 0.3 GB | 6 s, 0.1 GB | `302f51d6` |
| FlyBase/flybase-controlled-vocabulary 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 5 | 0 | 3 | 0 | 0 / 0 | 43 s, 0.5 GB | 4 s, 0.1 GB | `68667692` |
| FlyBase/flybase-controlled-vocabulary 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 35 / 35 | 14 | 4 | 17 | 0 | 0 / 0 | 105 s, 0.5 GB | 13 s, 0.2 GB | `68667692` |
| FlyBase/drosophila-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 4 | 0 | 3 | 0 | 0 / 0 | 37 s, 1.4 GB | 4 s, 0.1 GB | `68667692` |
| FlyBase/drosophila-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 27 / 27 | 8 | 3 | 16 | 0 | 0 / 0 | 91 s, 1.8 GB | 8 s, 0.1 GB | `68667692` |
| FlyBase/drosophila-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false MIR=false` | 68 / 68 | 49 | 3 | 16 | 0 | 0 / 0 | 171 s, 1.6 GB | 10 s, 0.1 GB | `68667692` |
| rsc-ontologies/rsc-cmo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 11 / 11 | 10 | 1 | 0 | 0 | 0 / 0 | 121 s, 1.0 GB | 7 s, 0.2 GB | `302f51d6` |
| rsc-ontologies/rsc-cmo 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 23 / 23 | 20 | 3 | 0 | 0 | 0 / 0 | 174 s, 0.7 GB | 12 s, 0.2 GB | `302f51d6` |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 8 | 1 | 0 | 0 | 0 / 0 | 47 s, 0.3 GB | 2 s, 0.1 GB | `302f51d6` |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 19 / 19 | 15 | 4 | 0 | 0 | 0 / 0 | 86 s, 0.3 GB | 3 s, 0.1 GB | `302f51d6` |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release_fast` | 19 / 19 | 16 | 3 | 0 | 0 | 0 / 0 | 144 s, 0.3 GB | 3 s, 0.1 GB | `302f51d6` |
| monarch-initiative/GENO-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 16 / 16 | 15 | 1 | 0 | 0 | 0 / 0 | 59 s, 0.5 GB | 3 s, 0.1 GB | `302f51d6` |
| hymao/hao 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 99 s, 0.8 GB | 8 s, 0.2 GB | `68667692` |
| hymao/hao 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 15 / 15 | 13 | 2 | 0 | 0 | 0 / 0 | 79 s, 0.8 GB | 12 s, 0.2 GB | `68667692` |
| hymao/hao 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 5 / 5 | 4 | 1 | 0 | 0 | 0 / 0 | 60 s, 0.8 GB | 5 s, 0.2 GB | `68667692` |
| GenEpiO/genepio 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 10 / 10 | 10 | 0 | 0 | 0 | 0 / 0 | 149 s, 0.9 GB | 17 s, 0.2 GB | `68667692` |
| GenEpiO/genepio 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 14 / 14 | 12 | 2 | 0 | 0 | 0 / 0 | 253 s, 0.8 GB | 16 s, 0.3 GB | `68667692` |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 6 / 6 | 5 | 1 | 0 | 0 | 0 / 0 | 137 s, 1.1 GB | 12 s, 0.5 GB | `68667692` |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 66 / 66 | 55 | 11 | 0 | 0 | 0 / 0 | 255 s, 1.3 GB | 28 s, 0.5 GB | `68667692` |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make IMP=FALSE PAT=FALSE MIR=FALSE wbbt.owl` | 3 / 3 | 3 | 0 | 0 | 0 | 0 / 0 | 55 s, 0.7 GB | 4 s, 0.1 GB | `68667692` |
| obophenotype/c-elegans-gross-anatomy-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' refresh-imports` | 8 / 8 | 5 | 2 | 1 | 0 | 0 / 0 | 32 s, 0.4 GB | 10 s, 0.2 GB | `68667692` |
| FoodOntology/foodon 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 16 / 16 | 14 | 2 | 0 | 0 | 0 / 0 | 331 s, 2.3 GB | 85 s, 0.7 GB | `68667692` |
| FoodOntology/foodon 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 20 / 20 | 15 | 5 | 0 | 0 | 0 / 0 | 359 s, 2.5 GB | 105 s, 0.7 GB | `68667692` |
| Multiomics-Analytics-Group/prefer_ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 6 | 3 | 0 | 0 | 0 / 0 | 185 s, 1.8 GB | 14 s, 0.3 GB | `302f51d6` |
| Multiomics-Analytics-Group/prefer_ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 22 / 22 | 17 | 5 | 0 | 0 | 0 / 0 | 331 s, 2.1 GB | 30 s, 0.5 GB | `302f51d6` |
| Multiomics-Analytics-Group/prefer_ontology 1.6 | `make IMP=FALSE PAT=FALSE MIR=FALSE prefer-base.owl` | 4 / 4 | 4 | 0 | 0 | 0 | 0 / 0 | 56 s, 1.6 GB | 5 s, 0.2 GB | `302f51d6` |
| insect-morphology/aism 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 6 | 1 | 0 | 0 | 0 / 0 | 216 s, 2.0 GB | 19 s, 0.5 GB | `302f51d6` |
| insect-morphology/aism 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 24 / 24 | 18 | 6 | 0 | 0 | 0 / 0 | 625 s, 2.9 GB | 47 s, 0.5 GB | `302f51d6` |
| EnvironmentOntology/environmental-exposure-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 8 | 0 | 0 | 0 | 0 / 0 | 162 s, 1.1 GB | 30 s, 0.5 GB | `68667692` |
| EnvironmentOntology/environmental-exposure-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 20 / 20 | 17 | 3 | 0 | 0 | 0 / 0 | 178 s, 1.6 GB | 55 s, 0.6 GB | `68667692` |
| EnvironmentOntology/environmental-exposure-ontology 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false MIR=false` | 52 / 52 | 48 | 4 | 0 | 0 | 0 / 0 | 304 s, 1.9 GB | 58 s, 0.6 GB | `68667692` |
| monarch-initiative/vertebrate-breed-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 11 / 11 | 9 | 2 | 0 | 0 | 0 / 0 | 2720 s, 4.2 GB | 254 s, 1.3 GB | `302f51d6` |
| monarch-initiative/vertebrate-breed-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 27 / 27 | 23 | 4 | 0 | 0 | 0 / 0 | 4244 s, 4.9 GB | 305 s, 1.3 GB | `302f51d6` |
| monarch-initiative/vertebrate-breed-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GITHUB_ACTION=true IMP=false MIR=false dadis-local-sync` | 0 / 0 | 0 | 0 | 0 | 0 | 0 / 0 | 1 s, 0.0 GB | 0 s, 0.0 GB | `302f51d6` |
| monarch-initiative/vertebrate-breed-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GITHUB_ACTION=true IMP=false MIR=false dadis-transboundary-sync` | 0 / 0 | 0 | 0 | 0 | 0 | 0 / 0 | 0 s, 0.0 GB | 1 s, 0.0 GB | `302f51d6` |
| obophenotype/c-elegans-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 14 / 14 | 12 | 2 | 0 | 0 | 0 / 0 | 201 s, 2.2 GB | 21 s, 0.4 GB | `68667692` |
| obophenotype/c-elegans-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 29 / 29 | 23 | 6 | 0 | 0 | 0 / 0 | 362 s, 2.5 GB | 34 s, 0.4 GB | `68667692` |
| obophenotype/c-elegans-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false MIR=false` | 75 / 75 | 71 | 4 | 0 | 0 | 0 / 0 | 292 s, 1.7 GB | 35 s, 0.4 GB | `68667692` |
| PHI-base/phipo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 7 / 7 | 7 | 0 | 0 | 0 | 0 / 0 | 102 s, 2.2 GB | 22 s, 0.6 GB | `302f51d6` |
| PHI-base/phipo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 27 / 27 | 19 | 8 | 0 | 0 | 0 / 0 | 289 s, 2.4 GB | 48 s, 0.6 GB | `302f51d6` |
| PHI-base/phipo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false MIR=false` | 73 / 73 | 66 | 7 | 0 | 0 | 0 / 0 | 297 s, 2.1 GB | 53 s, 0.6 GB | `302f51d6` |
| EcologicalSemantics/ecocore 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 10 / 10 | 6 | 4 | 0 | 0 | 0 / 0 | 75 s, 2.4 GB | 11 s, 0.4 GB | `68667692` |
| EcologicalSemantics/ecocore 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 17 / 17 | 11 | 6 | 0 | 0 | 0 / 0 | 362 s, 2.1 GB | 26 s, 0.4 GB | `68667692` |
| EcologicalSemantics/ecocore 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false MIR=false` | 16 / 16 | 12 | 4 | 0 | 0 | 2 / 2 | 353 s, 2.7 GB | 13 s, 0.4 GB | `68667692` |
| pombase/fypo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 8 | 0 | 0 | 0 | 0 / 0 | 252 s, 2.7 GB | 114 s, 0.6 GB | `68667692` |
| pombase/fypo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 32 / 32 | 26 | 6 | 0 | 0 | 0 / 0 | 644 s, 2.7 GB | 227 s, 0.9 GB | `68667692` |
| pombase/fypo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GITHUB_ACTION=true synonyms fix_quality_issue clear_obsoletes prepare_release_fast normalise_xsd_string` | 36 / 36 | 32 | 4 | 0 | 0 | 0 / 0 | 1311 s, 2.6 GB | 193 s, 1.1 GB | `68667692` |
| pombase/fypo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true ../patterns/definitions.owl` | 0 / 0 | 0 | 0 | 0 | 0 | 0 / 0 | 1 s, 0.0 GB | 1 s, 0.0 GB | `68667692` |
| pombase/fypo 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true refresh-imports` | 32 / 32 | 31 | 1 | 0 | 0 | 0 / 0 | 470 s, 5.9 GB | 160 s, 3.2 GB | `68667692` |
| mgijax/mammalian-phenotype-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 19 / 19 | 13 | 6 | 0 | 0 | 0 / 0 | 399 s, 3.3 GB | 138 s, 1.3 GB | `dc31f4a7` |
| mgijax/mammalian-phenotype-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 36 / 36 | 30 | 6 | 0 | 0 | 0 / 0 | 830 s, 3.3 GB | 264 s, 1.5 GB | `dc31f4a7` |
| mgijax/mammalian-phenotype-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true prepare_release_fast` | 36 / 36 | 30 | 6 | 0 | 0 | 0 / 0 | 801 s, 3.8 GB | 246 s, 1.5 GB | `dc31f4a7` |
| mgijax/mammalian-phenotype-ontology 1.6 | `make IMP=FALSE PAT=FALSE MIR=FALSE mp.owl` | 7 / 7 | 6 | 1 | 0 | 0 | 0 / 0 | 118 s, 2.2 GB | 34 s, 0.4 GB | `68667692` |
| mgijax/mammalian-phenotype-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true ../patterns/definitions.owl` | 36 / 36 | 36 | 0 | 0 | 0 | 0 / 0 | 64 s, 2.6 GB | 15 s, 0.3 GB | `68667692` |
| mgijax/mammalian-phenotype-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true remove_patternised_classes` | 2 / 2 | 1 | 1 | 0 | 0 | 0 / 0 | 4 s, 0.3 GB | 1 s, 0.1 GB | `3c7d4308` |
| mgijax/mammalian-phenotype-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true refresh-imports` | 32 / 32 | 30 | 2 | 0 | 0 | 0 / 0 | 1138 s, 6.3 GB | 329 s, 3.4 GB | `3c7d4308` |
| monarch-initiative/MAxO 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 13 / 13 | 13 | 0 | 0 | 0 | 0 / 0 | 297 s, 1.6 GB | 15 s, 0.3 GB | `302f51d6` |
| monarch-initiative/MAxO 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 19 / 19 | 18 | 1 | 0 | 0 | 2 / 2 | 536 s, 1.7 GB | 24 s, 0.4 GB | `302f51d6` |
| obophenotype/zebrafish-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 11 / 11 | 11 | 0 | 0 | 0 | 0 / 0 | 541 s, 6.2 GB | 243 s, 2.3 GB | `302f51d6` |
| obophenotype/zebrafish-phenotype-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 25 / 25 | 18 | 7 | 0 | 0 | 0 / 0 | 1017 s, 6.4 GB | 450 s, 2.7 GB | `302f51d6` |
| pato-ontology/pato 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 8 / 8 | 8 | 0 | 0 | 0 | 0 / 0 | 227 s, 1.4 GB | 18 s, 0.3 GB | `302f51d6` |
| pato-ontology/pato 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 21 / 21 | 19 | 2 | 0 | 0 | 0 / 0 | 624 s, 1.7 GB | 31 s, 0.4 GB | `302f51d6` |
| pato-ontology/pato 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GITHUB_ACTION=true prepare_release_fast` | 21 / 21 | 19 | 2 | 0 | 0 | 0 / 0 | 535 s, 1.3 GB | 39 s, 0.4 GB | `bbad7810` |
| pato-ontology/pato 1.7 | `make IMP=FALSE PAT=FALSE MIR=FALSE pato.owl` | 3 / 3 | 3 | 0 | 0 | 0 | 0 / 0 | 119 s, 1.3 GB | 8 s, 0.2 GB | `bbad7810` |
| pato-ontology/pato 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true recreate-components` | 0 / 0 | 0 | 0 | 0 | 0 | 0 / 0 | 1 s, 0.0 GB | 0 s, 0.0 GB | `bbad7810` |
| pato-ontology/pato 1.7 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx10G' GITHUB_ACTION=true refresh-imports` | 27 / 27 | 19 | 1 | 7 | 0 | 0 / 0 | 323 s, 4.9 GB | 161 s, 3.2 GB | `3c7d4308` |

In all: 117 lines over 39 repositories, and 2,092 files that either side wrote. 1,750 are the same bytes, 227 differ by chance, 110 hold a time, 5 were written by owlmake alone with the bytes they had, and 0 differ because of owlmake.

Built before, and here again:

| Repository | Line | Files, ODK / owlmake | Same bytes | By chance | A time | owlmake's | Exit, ODK / owlmake | ODK | owlmake | owlmake at |
|---|---|---|---|---|---|---|---|---|---|---|
| oborel/obo-relations 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release_fast` | 94 / 94 | 93 | 1 | 0 | 0 | 0 / 0 | 184 s, 0.3 GB | 6 s, 0.1 GB | `e0705799` |
| oborel/obo-relations 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 9 / 9 | 8 | 1 | 0 | 0 | 0 / 0 | 64 s, 0.3 GB | 2 s, 0.1 GB | `e0705799` |
| obophenotype/cell-ontology 1.6.1 | `make test IMP=false PAT=false MIR=false` | 35 / 35 | 30 | 3 | 1 | 1 | 0 / 0 | 1056 s, 6.4 GB | 255 s, 8.9 GB | `68667692` |
| obophenotype/cell-ontology 1.6.1 | `make IMP=FALSE PAT=FALSE MIR=FALSE cl-base.owl` | 18 / 18 | 18 | 0 | 0 | 0 | 0 / 0 | 741 s, 5.2 GB | 37 s, 4.2 GB | `68667692` |
| obophenotype/cell-ontology 1.6.1 | `make allocate-definitive-ids` | 1 / 1 | 1 | 0 | 0 | 0 | 0 / 0 | 18 s, 1.5 GB | 9 s, 0.5 GB | `68667692` |
| obophenotype/cell-ontology 1.6.1 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' prepare_release IMP=false PAT=false MIR=false` | 134 / 134 | 106 | 26 | 2 | 0 | 0 / 0 | 3197 s, 6.5 GB | 901 s, 8.9 GB | `3c7d4308` |
| obophenotype/bio-attribute-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 11 / 11 | 11 | 0 | 0 | 0 | 0 / 0 | 1117 s, 6.5 GB | 324 s, 2.9 GB | `854367f6` |
| obophenotype/bio-attribute-ontology 1.6 | `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false MIR=false` | 30 / 30 | 30 | 0 | 0 | 0 | 0 / 0 | 1288 s, 6.4 GB | 380 s, 3.2 GB | `3c7d4308` |

In all: 8 lines over 3 repositories, and 332 files. 297 are the same bytes, 31 differ by chance, 3 hold a time, and 1 differs because of owlmake.

The one that is owlmake's is `subsets/mouse-view.owl` in CL's test line. `3c630830` fixed it, and
CL's lines have not been run again with that commit yet.

## What differs by chance

Each of these is what make wrote in two ways itself, on the same input:

- The rows of a query with no `ORDER BY` (`edges.tsv`, `synonyms.tsv`, `xrefs.tsv`,
  `basic-report.tsv`, and the seed files `pre_seed.txt`, `ontologyterms.txt`,
  `simple_seed.txt.2.tmp`, `seed_aism_base.txt` and `fbcv_terms.txt`), the order of the
  values that a `GROUP_CONCAT` joins, and the numbers of unnamed nodes in them. A file is
  counted here only where make's two runs differ as well, and both sides have the same rows.
- The order of the edges in WBbt's OBO Graph files, and of two clauses of one term in
  Apollo-SV's `apollo_sv.obo` and `apollo_sv-full.obo`. Make's two runs differ there too.
- The rows of a query that a recipe joins on one line (MP's `patternised_classes.txt`), and
  the order of clauses of one term in OBO files of ECOCORE, PHIPO and ZP. Make's two runs differ
  in each of them. Three terms of ECOCORE's kept one order over five conversions of one
  `ecocore.owl` by ROBOT, which was not owlmake's; over 14, ROBOT gave both for each.
- The name of a term with several labels, in a comment of functional syntax
  (`# Class: obo:X (name)`), in a ROBOT report and in a Markdown diff. Mostly that is
  `oboInOwl:hasDbXref`. Where make's runs of a line gave one name and owlmake another, the
  ROBOT command was run again over the same file: over AISM's, 6 of 12 runs gave "has
  cross-reference" and 6 "database_cross_reference", and 5 gave "only in taxon" and 7
  "only_in_taxon"; over WBPhenotype's, 4 of 12 reports were owlmake's to the byte and 8 were
  make's.
- The numbers of four unnamed nodes in CL's human and mouse views and in
  `cl-plus-taxon-disjoints.ofn`: make's two runs number them in two ways.
- The bytes of CL's seven SQLite databases, which make's two runs lay out in two ways. They
  were compared by their rows (`databases.py`): every one of the 18 tables of each has the
  same rows on both sides, 6,871,896 in the largest.

"A time" is the time a mirror was downloaded (`*.info`), the minute of the build that the
FlyBase ontologies state in `oboInOwl:date`, and the clock in the log lines that CL keeps in
two of its reports.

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
| FYPO: `make test` and two releases stopped | `query --update --format ofn -o x.tmp` left the format unread, so `.tmp` named none. An `.owl` name would have been written as RDF/XML. | `an_updated_ontology_is_written_in_the_format_the_query_names` |
| ECOCORE: `ecocore-full.owl` | A merge took two axioms for one where they differ in which of their references are typed `xsd:string`, though ROBOT then has the references in another order and keeps both | `a_string_typed_in_one_axiom_alone_makes_two_where_it_moves_an_annotation` |
| ECOCORE: 2 `.obo` files | `equivalent_to_chain:` had no name after it | `a_frame_has_the_clauses_of_every_tag_in_order` |
| ECOCORE: 2 `.obo` files | An address that is the value of an annotation was written under the shorthand of the property it names: `xref: dc-creator` for `xref: dc:creator`. dev had this fix as well by the time of the merge, and its way was kept. | the same |
| PATO: `make test` and its releases stopped | The header of a mapping set that states a key twice (`license:`) was refused, where SSSOM-Java and sssom-py take the last value | `sets_are_transformed_as_recorded`, `the_set_commands_write_what_is_recorded_of_them` |
| VBO: 4 `.obo` files | The qualifiers of a clause came in the order of a hash set of another size: it is made for all the annotations of the axiom, and Java 11 (ODK 1.6 and 1.6.1) sizes it otherwise than Java 21 (ODK 1.7) at 12, 24 and so on | `a_frame_has_the_clauses_of_every_tag_in_order` |

| CL: `subsets/mouse-view.owl` and `human-view.owl` | **Other bytes from one run to the next.** `expand` named the blank nodes that the CONSTRUCT of an `OMO:0002000` macro makes by chance, so the ones no axiom holds were numbered by chance | `an_ontology_expands_to_the_same_blank_nodes_each_time` |

The rows down to FoodOn's were fixed in #1181, and the seven below them after it.

The fixtures of the tests are recorded from ROBOT, by the script that each test names.

## What was looked at and is no fault of owlmake's

- ZFA's `test` and `prepare_release` lines stop on both sides at its own ID ranges, two of
  which overlap.
- CHEMINF's `test` and `prepare_release` lines stop on both sides at the same file: with
  `MIR=false`, `imports/bfo_import.owl` needs `mirror/bfo.owl`, which a clean checkout has
  not. `make prepare_release` with the switches as they are was run as well.
- MAxO's `prepare_release` line stops on both sides: it asks GitHub for the last release of
  `maxo-annotations`, and gets no answer where these were built.
- ECOCORE's release with the pattern pipelines on stops on both sides: three of its patterns
  do not fit the DOSDP schema.
- VBO's two `dadis` lines, FYPO's `../patterns/definitions.owl` and PATO's
  `recreate-components` write no file on either side.
- `rsync` leaves a copy of the same size and time as it is, and owlmake copies it. PBPKO's
  five imports are therefore written on owlmake's side alone, with the same bytes: every
  file of the checkout has one time here.
- `Konclude -h`, which the ODK 1.6.1 image runs to print a version, sometimes never ends.
  The harness stops it after 15 seconds.

## Not measured

- FBbt, for want of FlyBase's server (above).
- ZP's update from ZFIN, eight makes in a row (`zfin-update.yml`), and its release with the
  ZFIN export tables (`release.yml`).
- A release with its imports made again, but for CHEMINF, OGMS, HANCESTRO, FBdv and WBls;
  `make refresh-imports` where a repository imports ChEBI, NCBITaxon, PRO or the like, but for
  FYPO, MP and PATO, whose workflows run it.
- Of the seven repositories built before, HPO, UBERON, DRON and uPheno were not built again.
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
