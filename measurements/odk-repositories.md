# The ODK repositories of the OBO Foundry: what owlmake plans, and what it refuses

Measured on 2026-12-29 (UTC). Nothing was built: every number here is of writing a plan
and of dry runs.

## What was looked at

| | |
|---|---|
| Registry | OBOFoundry/OBOFoundry.github.io, `registry/ontologies.yml` on 2026-12-29: 269 ontologies, 214 of them not obsolete, 208 of those on GitHub, in 201 repositories. |
| ODK repositories | **85** of the 201: those with a `*-odk.yaml` in a `src/ontology`, or a Makefile whose header says the ODK generated it. 11 are on ODK 1.7, 19 on 1.6.1, 17 on 1.6, 11 on 1.5.x, 8 on 1.4.x, 3 on 1.3.x, 10 on 1.2.x; 5 state no release and one says `"Unknown"`. |
| Beside them | 6 repositories whose Makefile descends from an early ODK and does not say so: MONDO, NGBO, AMPHX, CLYH, ORNASEQ, SCDO. They are counted apart. |
| owlmake before | dev at `ed03d53cc0010c2f6563f08e2ad49ebb0bbd7b82`, binary sha256 `651dc97aa8849cc6…` |
| owlmake after | the branch that adds this page, at `1c7aa0e47c7f95d7e95e5590f260bc2913087192`, binary sha256 `172ddff18be965d8…` |
| Reference | GNU Make 4.3, `make -n` in the same tree. No ODK image, no ROBOT. |

## How

For each repository, in a clean copy of the head of its default branch:

1. `om make --regenerate --plan-only`, with 10 GB and 300 seconds to do it in.
2. The Makefile, the files it includes and the `*-odk.yaml` were moved out of the tree.
3. `om make --list-targets`, and `om make -n` of each make line of the repository's
   workflows as it is written, with its `NAME=value`; of
   `make test IMP=false PAT=false MIR=false` where they run none; and, in every repository, of
   a bare `make`, `test`, `prepare_release` and `refresh-imports`.
4. `om make -n -B TARGET` of every target that list gives, beside `make -n -B TARGET`. The
   files that the commands of each say they write were compared, and which commands they are.

A line or a target that make refuses too is no fault of owlmake's, so the counts are of what
make accepts. What make refuses needs a file of the ODK's image (`/tools/obo.epm.json`), or one
the repository does not hold.

A comparison of dry runs shows a file that one of the two would not write and a command that one
would not run. It does not show that a command would write the same bytes.

## Result

| | ODK 1.6, 1.6.1, 1.7 | after | Older ODK, or no release stated | after | Descended from an early ODK | after |
|---|---|---|---|---|---|---|
| Repositories planned | 45 of 47 | 46 of 47 | 36 of 38 | 36 of 38 | 6 of 6 | 6 of 6 |
| … to a short file | 43 | 44 | 0 | 0 | 0 | 0 |
| Lines of their workflows | 81 of 82 | 82 of 83 | 22 of 30 | 23 of 30 | 22 of 22 | 22 of 22 |
| The QC line, where no workflow runs make | 0 of 1 | 1 of 1 | 10 of 11 | 11 of 11 | 4 of 5 | 4 of 5 |
| The four common lines | 165 of 169 | 173 of 173 | 101 of 116 | 106 of 116 | 10 of 12 | 10 of 12 |
| Every target of their lists | 6184 of 6247 | 6316 of 6320 | 3345 of 3556 | 3374 of 3556 | 684 of 692 | 684 of 692 |
| … that name other files than make | 658 | 21 | 212 | 231 | 3 | 3 |

Counted are the lines and targets that make accepts, in the repositories that are planned.

The older repositories name other files than make for about one target in sixteen. That was not
looked into: some of it is no difference, since the comparison reads shell text and a recipe may
copy a file only where it is there.

## What is left on the current releases

Refused, where make goes on: `make all_robot_plugins` of UBERON (EBISPOT/owlmake#1081),
`refresh-wikidata` of VBO, `refresh_mgi_mappings` of uPheno, and `docs/releases.md` of UBERON,
which needs the `uberon-odk.yaml` that was taken away. ZP is not planned.

The targets that name other files than make, each looked at:

| Targets | Why |
|---|---|
| `refresh-imports-excluding-large` of IDPO, ECOCORE, AISM, WBPHENOTYPE, CL and CHEMINF; `recreate-components` of DPO | No difference. The recipe of the mirror copies `tmp/mirror-X.owl` where that file is there, and under these switches nothing makes it. owlmake says so and prints no copy. |
| `prepare_release_fast`, `refresh-imports` and `refresh-imports-excluding-large` of OBA | No difference. The recipe of `definitions.owl` tests `PAT`, which these turn off. |
| `prepare_release_fast`, `reports/taxon-constraint-check.txt` and `tmp/taxslim-disjoint-over-in-taxon.owl` of CL | Of the dry run alone. The recipe starts a make inside `if [ ! -f … ]`, which `make -n` runs and `om make -n` prints. |
| `robot_diff_jenkins.txt` of MP, `hpo_phenotype_pipeline` and `migrate_subsumptions_to_edit` of HPO, `merge_eqs` and `synonyms` of FYPO | No difference. The comparison read a comment, or quoted text, as a command. |
| `mirror-obi`, `mirror-lipidmaps` and `mirror-swisslipids` of OBA | A phony name with no rule: make has nothing to do, and owlmake fetches that mirror. |

## Every repository

A plan is "short" where the file states what the repository decided, and "its own" where it
states the whole build. The last two columns are what owlmake accepts of what make accepts.

| Repository | ODK | Plan | Lines of the file / of the Makefiles | Its workflow lines, or the QC line | Every target of its list |
|---|---|---|---|---|---|
| ApolloDev/apollo-sv | v1.7 | short | 117 / 1051 | 1 of 1 | 99 of 99 |
| EnvironmentOntology/environmental-exposure-ontology | v1.7 | short | 332 / 1437 | 1 of 1 | 257 of 257 |
| foundingGIDE/fbbi | v1.7 | short | 44 / 862 | 1 of 1 | 72 of 72 |
| mcwdsi/OMRSE | v1.7 | short | 365 / 1562 | 1 of 1 | 134 of 134 |
| monarch-initiative/MAxO | v1.7 | short | 203 / 1221 | 1 of 1 | 111 of 111 |
| obophenotype/biological-spatial-ontology | v1.7 | short | 17 / 743 | 1 of 1 | 66 of 66 |
| obophenotype/c-elegans-gross-anatomy-ontology | v1.7 | short | 124 / 813 | 2 of 2 | 72 of 72 |
| obophenotype/human-phenotype-ontology | v1.7 | short | 1540 / 2482 | 7 of 7 | 547 of 547 |
| obophenotype/uberon | v1.7 | short | 2520 / 3189 | 3 of 4 | 456 of 457 |
| pato-ontology/pato | v1.7 | short | 108 / 1039 | 5 of 5 | 96 of 96 |
| ufbmi/dron | v1.7 | short | 1165 / 1244 | 0 of 0 | 133 of 133 |
| BioComputingUP/idpo | v1.6.1 | short | 40 / 881 | 1 of 1 | 92 of 92 |
| EBISPOT/hancestro | v1.6.1 | short | 184 / 882 | 1 of 1 | 87 of 87 |
| EcologicalSemantics/ecocore | v1.6.1 | short | 117 / 1046 | 2 of 2 | 129 of 129 |
| FlyBase/drosophila-anatomy-developmental-ontology | v1.6.1 | short | 546 / 1454 | 1 of 1 | 235 of 235 |
| FlyBase/drosophila-developmental-ontology | v1.6.1 | short | 239 / 873 | 1 of 1 | 91 of 91 |
| FlyBase/drosophila-phenotype-ontology | v1.6.1 | short | 348 / 1214 | 1 of 1 | 212 of 212 |
| FlyBase/flybase-controlled-vocabulary | v1.6.1 | short | 332 / 992 | 1 of 1 | 103 of 103 |
| FoodOntology/foodon | v1.6.1 | short | 155 / 864 | 1 of 1 | 82 of 82 |
| GenEpiO/genepio | v1.6.1 | its own | 865 / 859 | 1 of 1 | 81 of 81 |
| information-artifact-ontology/ontology-metadata | v1.6.1 | short | 52 / 778 | 1 of 1 | 71 of 71 |
| obophenotype/c-elegans-development-ontology | v1.6.1 | short | 93 / 767 | 1 of 1 | 73 of 73 |
| obophenotype/c-elegans-phenotype-ontology | v1.6.1 | short | 96 / 1029 | 1 of 1 | 209 of 209 |
| obophenotype/cell-ontology | v1.6.1 | short | 886 / 1718 | 3 of 3 | 232 of 232 |
| obophenotype/porifera-ontology | v1.6.1 | short | 23 / 760 | 1 of 1 | 79 of 79 |
| obophenotype/zebrafish-phenotype-ontology | v1.6.1 | refused | – / 1524 | – | – |
| OGMS/ogms | v1.6.1 | short | 44 / 867 | 1 of 1 | 90 of 90 |
| rsc-ontologies/rsc-cmo | v1.6.1 | short | 414 / 1020 | 1 of 1 | 101 of 101 |
| rsc-ontologies/rxno | v1.6.1 | short | 320 / 878 | 1 of 1 | 87 of 87 |
| semanticchemistry/semanticchemistry | v1.6.1 | short | 453 / 934 | 1 of 1 | 90 of 90 |
| bio-ontology-research-group/unit-ontology | v1.6 | short | 80 / 710 | 1 of 1 | 66 of 66 |
| cerivs/zebrafish-anatomical-ontology | v1.6 | short | 148 / 871 | 1 of 1 | 86 of 86 |
| cmungall/fix | v1.6 | short | 11 / 654 | 1 of 1 | 59 of 59 |
| cmungall/rex | v1.6 | short | 12 / 654 | 1 of 1 | 59 of 59 |
| hymao/hao | v1.6 | short | 79 / 703 | 1 of 1 | 65 of 65 |
| insect-morphology/aism | v1.6 | short | 71 / 850 | 1 of 1 | 92 of 92 |
| InSilicoVida-Research-Lab/pbpko | v1.6 | its own | 931 / 823 | 6 of 6 | 84 of 84 |
| mgijax/mammalian-phenotype-ontology | v1.6 | short | 233 / 1128 | 6 of 6 | 187 of 187 |
| monarch-initiative/GENO-ontology | v1.6 | short | 25 / 746 | 2 of 2 | 74 of 74 |
| monarch-initiative/vertebrate-breed-ontology | v1.6 | short | 243 / 996 | 3 of 3 | 96 of 98 |
| Multiomics-Analytics-Group/prefer_ontology | v1.6 | short | 75 / 865 | 2 of 2 | 93 of 93 |
| obophenotype/adult-mouse-anatomy-ontology | v1.6 | short | 15 / 689 | 3 of 3 | 61 of 61 |
| obophenotype/bio-attribute-ontology | v1.6 | short | 750 / 1536 | 3 of 3 | 217 of 217 |
| obophenotype/upheno | v1.6 | short | 1293 / 2090 | 2 of 2 | 455 of 456 |
| oborel/obo-relations | v1.6 | short | 503 / 1230 | 1 of 1 | 99 of 99 |
| PHI-base/phipo | v1.6 | short | 36 / 942 | 1 of 1 | 194 of 194 |
| pombase/fypo | v1.6 | short | 323 / 902 | 4 of 4 | 142 of 142 |
| nasa/LSDAO | v1.5.4 | its own | 1917 / 1061 | 0 of 2 | 47 of 140 |
| obophenotype/developmental-stage-ontologies | v1.5.4 | refused | – / 749 | – | – |
| PlantPhenoOntology/PPO | v1.5.4 | its own | 1233 / 920 | 1 of 1 | 115 of 115 |
| Radiobiology-Informatics-Consortium/RBO | v1.5.4 | its own | 1685 / 981 | 0 of 2 | 65 of 121 |
| terms4fairskills/FAIRterminology | v1.5.4 | its own | 885 / 745 | 1 of 1 | 83 of 83 |
| OBOFoundry/COB | v1.5.2 | its own | 1375 / 955 | 4 of 4 | 306 of 306 |
| oral-health-and-disease-ontologies/ohd-ontology | v1.5.2 | its own | 1591 / 1246 | 0 of 1 | 141 of 148 |
| h3abionet/afpo | v1.5.1 | its own | 981 / 772 | 0 of 1 | 80 of 82 |
| insect-morphology/colao | v1.5.1 | its own | 679 / 646 | 1 of 1 | 64 of 64 |
| adeans/gallont | v1.5 | its own | 805 / 678 | 1 of 1 | 79 of 79 |
| obophenotype/xenopus-phenotype-ontology | v1.5 | its own | 1309 / 921 | 1 of 1 | 305 of 307 |
| obophenotype/provisional_cell_ontology | v1.4.3 | its own | 1515 / 987 | 1 of 1 | 130 of 133 |
| Planteome/plant-stress-ontology | v1.4.3 | its own | 953 / 720 | 1 of 1 | 130 of 130 |
| futres/fovt | v1.4.1 | its own | 1009 / 679 | 1 of 1 | 99 of 99 |
| insect-morphology/lepao | v1.4 | its own | 644 / 578 | 1 of 1 | 59 of 61 |
| monarch-initiative/SEPIO-ontology | v1.4 | its own | 714 / 586 | 1 of 1 | 68 of 68 |
| obo-behavior/behavior-ontology | v1.4 | its own | 1082 / 699 | 1 of 1 | 93 of 93 |
| obophenotype/dicty-phenotype-ontology | v1.4 | its own | 982 / 739 | 1 of 1 | 189 of 189 |
| obophenotype/planaria-ontology | v1.4 | its own | 1180 / 861 | 1 of 1 | 164 of 164 |
| allysonlister/swo | v1.3.2-dev | its own | 806 / 606 | 1 of 1 | 73 of 73 |
| uflcod/emotion-response-ontology | v1.3.1 | its own | 834 / 849 | 1 of 1 | 83 of 83 |
| uflcod/pain-ontology | v1.3.1 | its own | 860 / 929 | 0 of 1 | 106 of 106 |
| BiodiversityOntologies/bco | v1.2.30 | its own | 571 / 415 | 1 of 1 | 41 of 41 |
| luis-gonzalez-m/Collembola | v1.2.29 | its own | 640 / 517 | 1 of 1 | 53 of 53 |
| Exercise-Medicine-Ontology/EXMO | v1.2.27 | its own | 475 / 390 | 1 of 1 | 31 of 31 |
| microbial-conditions-ontology/microbial-conditions-ontology | v1.2.24 | its own | 921 / 621 | 1 of 1 | 88 of 88 |
| ybradford/zebrafish-experimental-conditions-ontology | v1.2.23 | its own | 581 / 395 | 1 of 1 | 41 of 58 |
| CompositionalDietaryNutritionOntology/cdno | v1.2.22 | its own | 661 / 443 | 1 of 1 | 70 of 70 |
| echinoderm-ontology/ecao_ontology | v1.2.22 | its own | 561 / 384 | 1 of 1 | 46 of 46 |
| PopulationAndCommunityOntology/pco | v1.2.21 | its own | 550 / 365 | 1 of 1 | 65 of 65 |
| obophenotype/planarian-phenotype-ontology | v1.2.20 | its own | 812 / 518 | 1 of 1 | 143 of 143 |
| BRENDA-Enzymes/BTO | v1.2.19 | its own | 506 / 369 | 1 of 1 | 44 of 44 |
| data2health/contributor-role-ontology | not stated | its own | 247 / 181 | 1 of 1 | 25 of 25 |
| geneontology/unipathway | not stated | refused | – / 246 | – | – |
| obophenotype/developmental-mouse-anatomy-ontology | not stated | its own | 161 / 114 | 1 of 1 | 14 of 14 |
| obophenotype/fungal-anatomy-ontology | not stated | its own | 207 / 137 | 1 of 1 | 22 of 22 |
| OHPI/ohpi | not stated | its own | 1153 / 606 | 1 of 1 | 155 of 155 |
| Superraptor/GSSO | Unknown | its own | 526 / 648 | 1 of 1 | 57 of 57 |
| Dalalghamdi/NGBO | not stated | its own | 184 / 105 | 1 of 1 | 19 of 19 |
| EBISPOT/amphx_ontology | not stated | its own | 123 / 103 | 1 of 1 | 11 of 11 |
| EBISPOT/clyh_ontology | not stated | its own | 121 / 101 | 1 of 1 | 11 of 11 |
| monarch-initiative/mondo | not stated | its own | 6451 / 3459 | 22 of 22 | 621 of 621 |
| safisher/ornaseq | not stated | its own | 165 / 96 | 0 of 1 | 7 of 15 |
| scdodev/scdo-ontology | not stated | its own | 194 / 122 | 1 of 1 | 15 of 15 |
