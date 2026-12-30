# OBA measured against ODK

A person who switched OBA to owlmake today, with the `Makefile`, `oba.Makefile` and `oba-odk.yaml` deleted, would get
the same release: all 12 published files are byte for byte the ones ODK writes, the CI checks give the same results, and
both take about a quarter of the time. They would find that OBA's release stops today, as it does with ODK, until one
row of `entity_attribute_part_of.tsv` is changed, because the Cell Ontology has made a term it uses obsolete. They would
also find that five targets run by hand, no part of a release or a check, need tools owlmake does not have:
`oak_match`, `documentation`, `oak_diff`, `phenotype_mappings` and `protein-matches`.

## The measurement of 30 December 2026

| | |
|---|---|
| Repository | `obophenotype/bio-attribute-ontology` at `e316892c8ff596fbf4002e6b92ebfc12091dd4ae`, the head of its default branch |
| owlmake | `dev` at `6d541234dbacad42725c5a589bd910aaa93fc17b` (om 0.5.0), `cargo build --profile fast`, sha256 of the binary `9d857de82d2b…`; not rebuilt while anything ran |
| ODK | `obolibrary/odkfull:v1.6`, image `sha256:b8fc72dcd7e0…`, the one of 19 December: ROBOT 1.9.8, dosdp-tools 0.19.3, sssom 0.4.16, GNU Make 4.3 |
| Machine | 4 CPUs, 16 GB of memory, no swap |

The binary was checked against its commit by what it does: `om __emulation-page` prints that commit's
`docs/emulation.md`, and a build with `export AT ?= $@`, which the last commit of `dev` brought, works from its plan.

Each pair of builds started from two copies of one clean checkout and ran the same line, `make` on one side and
`om make` on the other, on the same day. In owlmake's copy `om make --plan-only --regenerate` had written
`owlmake.yaml` (544 lines, the same bytes in every copy) and the three build files had then been moved out. `run.sh`,
`run.bat` and `run.sh.conf` stayed. The machine that ran `om` has none of robot, dosdp-tools, sssom, runoak, j2,
relation-graph, semsql, owltools or amm.

The files compared are those either side wrote or removed, and those `om make --list-files` names (125).
`om make --list-targets` names 249 targets, the same with the Makefile in the tree and without it. The tables in
`bio-attribute-ontology/` hold every path.

| build | paths | identical | different | carried | absent on both | ODK only | owlmake only | moved out |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| release as OBA stands, `prepare_release -B` (stops on both sides) | 165 | 114 | 2 | 8 | 33 | 4 | 1 | 3 |
| release with the row corrected | 182 | 131 | 5 | 7 | 31 | 4 | 1 | 3 |
| CI, `test IMP=false PAT=false MIR=false` | 130 | 11 | 0 | 11 | 104 | 0 | 1 | 3 |
| a pattern and its table added, both lines of `dosdp.yml` | 134 | 33 | 0 | 10 | 87 | 0 | 1 | 3 |
| the same with terms the report refuses (stops on both sides) | 132 | 31 | 0 | 10 | 87 | 0 | 1 | 3 |

- **Carried:** neither side wrote it and both hold the committed bytes. In the finished release these are
  `docs/metrics.md`, four `curation/protein-*-matches.tsv`, `reports/oak-metrics.yml` and `reports/robot-metrics.yml`.
- **Absent on both:** in the release, the `oba*` files of `src/ontology` and two intermediates that OBA's `CLEANFILES`
  removes, and files only its hand-run targets make. In the other builds, whatever the switches turn off.
- **ODK only:** `debug.log` and three plugin jars of ROBOT's. **owlmake only:** `owlmake.yaml`.

| build | ODK | owlmake |
|---|---|---|
| release as OBA stands | exit 2, 2,874 s | exit 2, 582 s, 4.7 GB |
| release with the row corrected | exit 0, 3,515 s, 13.7 GB | exit 0, 859 s, 4.7 GB |
| CI | exit 0, 940 s | exit 0, 222 s, 2.5 GB |
| added pattern, first line, then second | exit 0, 125 s and 905 s | exit 0, 49 s and 215 s |

### The release

**As OBA stands it finishes with neither.** CL:0002485 (retinal melanocyte) is obsolete in today's Cell Ontology and
OBA:0005018 in `entity_attribute_part_of.tsv` uses it. The report has two errors,
`biological-attribute-child-violation` and `obsolete-filler-violation`, the same on both sides, and both exit 2 there.
The CI line passes because `IMP=false` keeps the committed import, where the term is not obsolete.

To compare a whole release, that row was changed in both copies, to CL:0002586 (retinal pigment epithelial cell). It is
a stand-in for whatever OBA's curators choose, and it does not change the plan. **All 12 release files,
`oba{,-base,-basic,-full}.{owl,obo,json}`, are then identical**, and so are every download and mirror, every pattern
module, `definitions.owl`, `pattern.owl`, the reports of the checks and the mapping file.

Five files differ, and none of the differences reaches a release file:

| file | ODK bytes | owlmake bytes | what differs | ROBOT run again on the same input |
|---|---:|---:|---|---|
| `imports/merged_import.owl` | 54,701,171 | 54,701,183 | one comment line, which names RO:0004024 by one or the other of its two labels | 4 runs, 2 results: 3 are ODK's file, 1 is owlmake's file byte for byte |
| `reports/release-diff.md` | 38,634 | 38,439 | 30 lines, which name OBA:0005018 by its old or its new label | 3 runs alone gave owlmake's text (but for the path in its "Loaded from" line), the build gave the other |
| `tmp/pre_seed.txt` | 2,426,883 | 2,426,883 | the order of the lines | 3 runs, 3 orders, the same lines |
| `tmp/ontologyterms.txt` | 1,632,416 | 1,632,416 | the order of the lines | 3 runs, 3 orders, the same lines |
| `tmp/pattern_owl_seed.txt` | 2,921 | 2,921 | the order of the lines | 3 runs, 3 orders, the same lines |

**All five are files ROBOT writes differently from one run to the next, and none is a fault of owlmake's.** For the
comment line it is so in an ontology of six annotations: of 8 runs of `robot convert -f ofn` on two labels of
RO:0004024 and four comments of other terms, 5 took one label and 3 the other. Of 5 runs of owlmake, all
took the same.

### The nine files that differed on 19 December

| file | today |
|---|---|
| `tmp/mirror-hp.owl`, `mirror/hp.owl`, `mirror/merged.owl` | identical |
| `reports/basic-report.tsv` | identical |
| `tmp/construct_pato_attribute.ttl` | identical, and equal to three more runs of ROBOT |
| `tmp/pre_seed.txt`, `tmp/ontologyterms.txt`, `tmp/pattern_owl_seed.txt` | still differ, because ROBOT does from itself |
| `reports/release-diff.md` | still differs, because ROBOT does from itself |

`imports/merged_import.owl`, identical on 19 December, is new among those that differ. It was identical again in the
release that stopped.

### A pattern table added after the plan was written (#161)

The plan keeps its bytes and `--list-targets` gains the new table's two files.

- **A pattern with its table** (`disease_remission`, new): both lines of `dosdp.yml` pass on both sides, with the 33
  files they write identical.
- **The table alone:** both sides exit 2, name the missing pattern and write nothing.
- **A pattern whose terms are not below "biological attribute":** the first line passes on both sides. In the second
  the report refuses the two terms by name on both sides and both exit 2. The 31 files they write are identical.

### The five targets of #1254

**Neither the release nor the checks depend on them.** ODK's logs of every command it ran in both releases, and
`make -n` of the release and CI lines, name none of runoak, relation-graph and j2, and owlmake finished the release,
the CI line and the pattern lines on a machine without them. All five are run by hand. Asked for one, owlmake says:

| target | what owlmake does |
|---|---|
| `oak_match` | exit 2, ``runoak: unsupported option `--text-file` `` |
| `documentation` | exit 2, ``runoak: unsupported option `--has-prefix` ``, after making `oba-base.db` itself |
| `oak_diff` | exit 2 at the download of `vt.owl`, which this machine may not fetch. In a small Makefile, `diff-via-mappings` gives ``unsupported option `--mapping-input` `` |
| `phenotype_mappings` | exit 2 before it comes to `relation-graph`: 442 classes of the merged ontology are unsatisfiable. ROBOT finds the same 442, so ODK's would stop there too. In a small Makefile a missing `relation-graph` gives `/bin/sh: 1: relation-graph: not found` |
| `protein-matches` | exit 0 on both sides, nothing to do: its files are committed and up to date. With a changed input it would call `runoak annotate`, as `oak_match` does |

- The messages name an option and not the thing that is missing, which is the subcommand (`annotate`, `statistics`,
  `diff-via-mappings`). `lexmatch` is named: ``unsupported command `lexmatch` ``.
- A `runoak` installed on the machine is not used, since the name is owlmake's own command. So installing OAK, as OBA's
  `dependencies` target does, does not make these work. An installed `relation-graph` is used.
- `documentation` leaves the committed `reports/oak-metrics.yml` empty when it fails, and the next run takes the empty
  file as made. OBA's build has no `.DELETE_ON_ERROR`, so make would leave the same.

The 442 were compared on a part of the merged ontology that `om extract --method BOT` cut for them, since ROBOT needs
more memory for the whole than there was. What is unsatisfiable in a part is unsatisfiable in the whole.

### OBA's other targets

30 more lines were run on both sides, each from one released tree (`own-targets.tsv`). All 30 exit alike, and
every file both sides wrote is identical. One side alone wrote ROBOT's plugin jars and, where the download of `vt.owl`
fails, the empty file `wget -O` leaves, which owlmake leaves out on purpose.

### Not measured

- `clean`, `pattern_clean`, `update_repo`, `update_patterns`, `download_patterns`, `normalize_src` and
  `normalize_obo_src`, which delete or rewrite files of the repository; `update_docs` and `public_release`, which
  publish; `dependencies`, which installs Python packages.
- `oba_reports`, which starts Docker by `run.sh`; `refresh-imports` and its relatives; `prepare_release_fast`,
  `test_fast`, `qqq`, `prepare_oba_alignment`, `tmp/obo.epm.json`; and `base_unsat`, which picks ten classes at random.
- `reports/robot-metrics.yml`: owlmake writes it in 20 s. ODK's `robot measure --metrics all` had not finished after 17
  minutes and was stopped, so there is nothing to compare.
- What needs `vt.owl` (`tmp/vt-base.owl`, `reports/oba-alignment-vt.tsv`, and `oak_diff` as a whole), and ODK's side of
  the five targets above.
- A tree without `run.sh`, `run.bat` and `run.sh.conf`.

# The measurement of 19 December

Ontology of Biological Attributes (`obophenotype/bio-attribute-ontology`),
built the way its release workflow and CI build it, once with ODK and once
with `om make` from `owlmake.yaml` alone, with the `Makefile`, `oba.Makefile`
and `oba-odk.yaml` moved out of the tree. Every file each side wrote, or that
`om make --list-files` names, is compared byte for byte.

**Result.** All 12 release files published at the repository root
(`oba{,-base,-basic,-full}.{owl,obo,json}`) are byte-identical to ODK's, as
are `imports/merged_import.owl`, `../patterns/definitions.owl`, `pattern.owl`,
every pattern module, both components, the ROBOT report, the profile
validation, and every download and mirror but the hp mirror and the merged
mirror that contains it. On dev (3de70e6) 21 files differed, `oba-base.*`
and `oba-basic.*` among them. Four fixes on this branch bring that to 9.
Five of the nine carry three owlmake defects left unfixed: the two hp mirror
files and the merged mirror, an intermediate Turtle file, and a QC report.
The other four are files where ROBOT does not agree with itself on identical
input. The CI QC line matches ODK on every file both sides wrote.
A pattern table added after the plan was written is picked up the same way
by both builds (#161).

## What was measured

| | |
|---|---|
| Repository | `obophenotype/bio-attribute-ontology` at `ca144ae16734552f36bada794e5f3f0f6511e057` (master head on 2026-12-19; issue #172 looked at 0a8b7d8) |
| owlmake, first measurement | `dev` at `3de70e6` (om 0.5.0), `cargo build --profile fast`, binary sha256 `18e61b16f8b9…` |
| owlmake, final measurement | this branch at `4fe29fe` (the four fixes below), binary sha256 `8dfac904ae23…`, rebuilt at that commit to the same bytes |
| ODK | `obolibrary/odkfull:v1.6`, the tag `run.sh.conf` sets and the image `qc.yml` and `dosdp.yml` name; image `sha256:b8fc72dcd7e0…`. ROBOT 1.9.8, dosdp-tools 0.19.3, sssom 0.4.16, GNU Make 4.3 |
| Machine | 4 CPUs, 15 GB RAM, Linux, Docker 29.9 |

## How it was run

Each build ran in its own fresh clone of the commit. Every tree has a stamp
file touched right after its checkout.

**ODK release** (tree `odk-rel`): in `src/ontology`,
`sh run.sh make prepare_release -B`, the command
`docs/odk-workflows/ReleaseWorkflow.md` gives. `run.sh` and `run.sh.conf` are
as committed (`ODK_TAG=v1.6`, `ODK_JAVA_OPTS=-Xmx14G`, `ODK_DEBUG=yes`). This
machine reaches the network only through an HTTPS proxy with its own CA, so
`run.sh` was given
`ODK_DOCKER_OPTIONS="--network host -v <proxy CA>:/etc/ssl/certs/ca-certificates.crt:ro -v <JVM truststore with that CA>:/etc/ssl/certs/java/cacerts:ro -e HTTPS_PROXY=… -e https_proxy=… -e REQUESTS_CA_BUNDLE=… -e SSL_CERT_FILE=…"`,
and was run under `script` for the TTY its `docker run -ti` needs. Nothing
else was changed. 1 h 11 min 27 s, peak 12.96 GB, exit 0.

**ODK CI** (tree `odk-ci`): `qc.yml`'s line in `obolibrary/odkfull:v1.6` with
the repository at `/work`, as the workflow's container job runs it:
`cd src/ontology && make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false`.
19 min 18 s, exit 0.

**owlmake** (trees `om-rel`, `om-ci`, and `om-rel3` for the final release):
in `src/ontology`, `om make --plan-only --regenerate`; then
`mv Makefile oba.Makefile oba-odk.yaml` out of the tree; then the same lines
with `om make` where `make` stood:

- release: `om make prepare_release -B`. On dev, 34 min 13 s, peak 9.6 GB,
  exit 0. Final measurement: 42 min 16 s, peak 9.6 GB (its first 13 minutes shared the machine with the pattern-tree run below), exit 0.
- CI: `om make ROBOT_ENV=ROBOT_JAVA_ARGS=-Xmx6G test IMP=false PAT=false MIR=false`.
  15 min 33 s, peak 3.1 GB, exit 0. Part of this run overlapped ODK's
  release, so both slowed.

`ROBOT_ENV` and `GITHUB_ACTION` are names OBA's build never reads. owlmake
took them as such and passed them to the environment, as make does. OBA's own
QC script `src/scripts/check_pattern_tsvs.py` ran under the machine's
`python3` (3.13, PyYAML 6.0.3): repository content, which owlmake runs and
does not reimplement. Everything else ran as owlmake's own commands. ROBOT,
dosdp-tools and sssom are not installed on this machine.

**The plan.** `owlmake.yaml` is 657 lines. Six checkouts wrote it, with the
dev binary and with both fixed binaries, and the bytes were identical every
time. It states OBA's options and its own targets: the `oba-full.owl`
override, the SwissLipids, LipidMaps and OBI mirrors, the definitions
post-processing, and the QC targets added to `test`. The pattern tables are
recorded as the pattern `each: src/patterns/data/default/*.tsv`, not as
names. The CI line builds under `IMP=false PAT=false MIR=false`, a flag
combination other than the one the plan was written under, from the plan
alone. owlmake built it without asking for the plan to be regenerated.

## How the files were compared

The comparison set is derived, not listed by hand. It is the union of:

- every file either side wrote: newer than its tree's checkout stamp, or
  absent from the checkout. That second test catches downloads `wget` dates
  by the server: `tmp/current-release.owl` carries 2026-10-10 07:28;
- every committed file either side deleted;
- every name `om make --list-files` prints (144; `--list-targets` prints
  239).

Each path is identical, different (byte counts on both sides and the first
difference), carried (neither side wrote it; both hold the checked-out
bytes), written by one side only, or absent on both, and every class but
identical gets a reason in the tables at the end. `scripts/compare_trees.py`
does this:
`python3 scripts/compare_trees.py <odk tree> <odk stamp> <om tree> <om stamp> <list-files output> <out.tsv>`.

Both release builds downloaded their own mirrors: ODK from 01:05 to 01:13,
the final owlmake run about three hours later. Every download and every
mirror built from one is byte-identical except the hp mirror, which differs
in how one downloaded file was written (below), so upstream did not move
between the builds.

Where a difference was put down to the reference, ODK's own command was
rerun on identical input in the same image (three times unless noted) to
show that it disagrees with itself.

## Results

### Release: `prepare_release -B`

| | identical | different | carried | ODK only | owlmake only | absent on both | moved out |
|---|---:|---:|---:|---:|---:|---:|---:|
| dev 3de70e6 | 115 | 21 | 7 | 4 | 26 | 52 | 3 |
| this branch (final) | 127 | 9 | 7 | 4 | 26 | 52 | 3 |

228 paths each time. The ODK-only files are ODK's debug log and three ROBOT
plugin jars. The owlmake-only files are the plan and owlmake's cache directory
`src/ontology/.owlmake-odk-tmp/` (about 600 MB, with its own `.gitignore`).

The nine files still different, by cause:

| file | ODK bytes | owlmake bytes | cause |
|---|---:|---:|---|
| `src/ontology/tmp/mirror-hp.owl`, `mirror/hp.owl` | 48,548,333 | 48,570,212 | owlmake defect, not fixed: a shared blank node (below) |
| `src/ontology/mirror/merged.owl` | 903,670,939 | 903,692,820 | contains the hp mirror |
| `src/ontology/reports/basic-report.tsv` | 7,863,519 | 7,863,519 | owlmake defect, not fixed: `GROUP BY` row order |
| `src/ontology/tmp/construct_pato_attribute.ttl` | 77,924 | 77,924 | owlmake defect, not fixed: Turtle order of a `CONSTRUCT` |
| `src/ontology/reports/release-diff.md` | 47,706,283 | 47,704,704 | ROBOT disagrees with itself; owlmake matches ROBOT run on its own |
| `src/ontology/tmp/pre_seed.txt` | 2,424,799 | 2,424,799 | ROBOT disagrees with itself (row order) |
| `src/ontology/tmp/ontologyterms.txt` | 1,631,052 | 1,631,052 | ROBOT disagrees with itself (row order) |
| `src/ontology/tmp/pattern_owl_seed.txt` | 2,921 | 2,921 | ROBOT disagrees with itself (row order) |

None of the nine feeds a release file: the import extracted from the merged
mirror and everything built from the three seed lists are identical. Of the
nine, only `reports/release-diff.md` is committed to the repository, and it
is the file ROBOT writes either way.

An earlier re-measure, with every fix but 9874a2f (which changes nothing in
a successful build), gave the same class for each of the 228 paths.

### CI QC: `qc.yml`'s `test IMP=false PAT=false MIR=false`

164 paths: 11 identical, 0 different, 12 carried, 16 owlmake only (the plan
and owlmake's cache), 122 absent on both, 3 moved out. The 11 are every file
the QC wrote on either side: `oba-full.owl`, `oba.owl`,
`reports/oba.owl-obo-report.tsv`,
`reports/validate_profile_owl2dl_oba.owl.txt`, `tmp/merged-oba-edit.ofn`,
`tmp/oba-preprocess.owl`, `tmp/validate.ofn`, both components and their
stamps. Both ran every check and passed it: `validate_idranges`,
`reason_test`, `sparql_test` (four queries, 0 violations), the report (16
warnings, 0 errors), the DL profile, and OBA's own `check_children_oba`,
`check_unlabelled_imports`, `validate_dosdp_patterns` and `check_pattern_tsvs`.
That run was on dev. None of the fixes touches anything this line runs.

### A pattern table added after the plan was written (#161)

Two more fresh clones (`odk-pat`, `om-pat`). owlmake's was planned and its
build configuration moved out. Then
`src/patterns/data/default/disease_onset.tsv` was copied, in both trees, to
`disease_onset_copy.tsv`, and the two lines of `dosdp.yml` were run: first
`make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' GITHUB_ACTION=true ../patterns/definitions.owl`,
then `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false MIR=false`.

- **The plan does not change.** `om make --list-targets` gains
  `../patterns/data/default/disease_onset_copy.ofn` and `….txt`, and
  `owlmake.yaml` is the same bytes as before the copy.
- **A copied table alone, as asked.** Both builds take the copy into the
  batch, and both stop because it has no pattern. ODK prints
  `Pattern doesn't exist: disease_onset_copy`, exits 2 and writes no module.
  owlmake on dev stopped on the missing `disease_onset_copy.yaml` with exit 1,
  after writing six modules. At `4fe29fe` it stops the same way before
  writing any (9874a2f), in a fresh clone set up the same way.
- **The table with its pattern copied too** (`disease_onset_copy.yaml`).
  Both builds succeed. All 19 modules, `disease_onset_copy.ofn` among them,
  and `definitions.owl` are byte-identical between the trees, and both wrote
  the same set of files. The second line then fails the same way on both
  sides: `check_pattern_tsvs: 52 error(s)`, one per `defined_class` the copy
  repeats, after every other check passed. Across both lines, owlmake wrote
  the same 33 files ODK wrote, all identical (19 modules, `definitions.owl`,
  `oba-full.owl`, `oba.owl`, the report, the profile validation and the
  intermediates), and otherwise only its plan and cache. The first line ran
  with this branch before 9874a2f, the second at `4fe29fe`.

## Fixes on this branch

Each commit has a test that was run failing without its change, and its
message holds the measured bytes.

1. **0e86385 Make DOSDP definitions before a recipe that reads them, and
   generate them once per run.** A recipe target that needed
   `definitions.owl` or a pattern module ran the pattern stage only when the
   file was missing. Under `-B`, or with tables newer than their modules, the
   committed `definitions.owl` was merged into `tmp/merged-oba-edit.ofn` as
   it stood. The release then generated the definitions three times. The
   later passes read CL's labels from the refreshed import (`mature
   enterocyte` for `enterocyte`), so `oba-full.owl` (built for `test`) came
   from the first file and `oba-base`/`oba-basic` from the second. Now the
   pattern stage brings them up to date wherever they are needed and runs
   once per run, where make would. Fixed `definitions.owl`, three modules and
   the six `oba-base.*`/`oba-basic.*` files. In OBA's tree the committed
   `definitions.owl` differed from a fresh one only in its date, so the
   stale merge itself did not change a file here. It would in any release cut
   after a table changed without `definitions.owl` being regenerated.
2. **9874a2f Read every DOSDP template before writing a pattern module.** A
   table without its pattern left the modules of the tables ahead of it
   written. dosdp-tools writes none (the #161 case above).
3. **3ae5fc2 List DOSDP terms that share a hash in the order they were
   found.** Three pairs of PR IRIs in `entity_attribute_location.txt` share
   one Java String hash. owlmake ordered such a collision alphabetically,
   where the hash set keeps insertion order. The new fixture's expected lists
   come from dosdp-tools 0.19.3 and 0.20.0.
4. **4fe29fe Quote SSSOM header texts that YAML 1.1 reads as dates, truth
   values or numbers.** `sssom annotate --mapping_date 2026-12-19` wrote
   `mapping_date: 2026-12-19`, where sssom writes `'2026-12-19'` (and `'yes'`
   for a title of `yes`). Fixed `src/mappings/pato_attribute_value.sssom.tsv`.

## Differences left, and why

- **The hp mirror: a shared blank node.** `tmp/hp-download.owl` (identical
  on both sides) gives HP_0000871 an annotated `owl:equivalentClass` and a
  `rdfs:subClassOf` to the same anonymous class expression, held as one
  blank node. After `robot convert`, OWLAPI still points both edges at that
  node by `rdf:nodeID` (40 `rdf:nodeID`s against owlmake's 30). owlmake keeps
  the node for the annotated edge and writes the `subClassOf` target inline.
  `src/io/genid.rs` and `src/io/owlrdf.rs` reproduce OWLAPI's object-identity
  sharing for other shapes, an operand shared with an annotated node among
  them, but not for this one. Only the two mirror files and `mirror/merged.owl`
  carry it.
- **`reports/basic-report.tsv`: `GROUP BY` order.** Same 95,460 rows; 22,868
  lines are in other places, in short local swaps. ROBOT's three reruns are
  identical to ODK's file. owlmake emulates Jena's group table
  (`src/sparql.rs`) but gets the order within it wrong for this query
  (`GROUP BY ?cls ?def` with `group_concat`, under `--use-graphs true`). Not
  investigated further.
- **`tmp/construct_pato_attribute.ttl`: `CONSTRUCT` to Turtle.** The pattern
  opens with `?parent rdfs:subClassOf+ PATO:0000001`. owlmake reproduces the
  walk for `*` (`tests/cli.rs`), not this one: 362 lines differ in subject
  and object order. ROBOT's three reruns are identical to ODK's file. The
  JSON and the SSSOM file made from it are identical.
- **`reports/release-diff.md`: the reference disagrees with itself.** The
  728 differing lines are entities whose `rdfs:label` changed since the
  published release, such as LipidMaps' `(5z7e)-(3s)-262626…` becoming
  `(5Z,7E)-(3S)-26,26,26,…`. ROBOT 1.9.8 builds its label lookup over
  `Sets.newIdentityHashSet()` of the two ontologies (`DiffOperation`), so the
  side whose label wins depends on identity hash codes. ODK's in-build run
  took the new labels. ODK's command rerun standalone on the same two files
  took the old ones three times, and the rerun with the byte-identical
  command line wrote owlmake's file byte for byte (md5 `417908609a…`).
- **`tmp/pre_seed.txt`, `tmp/ontologyterms.txt`, `tmp/pattern_owl_seed.txt`:
  the reference disagrees with itself.** Each is a `SELECT` without
  `ORDER BY`. ROBOT's three reruns on identical input give three different
  orders, none equal to ODK's in-build file. The sorted contents of all five
  versions are identical. All three feed only `sort | uniq`.

## Found outside what OBA exercises

- **The `PAT` group is chosen by name.** `src/odk/planner.rs` puts into the
  `patterns` group every target whose name contains `pattern` or ends in
  `definitions.owl`. For `MIR`-guarded rules it reads the guard instead.
  `PAT=false` steers only owlmake's dosdp stage, so a rule inside
  `ifeq ($(PAT),true)` without "pattern" in its name runs under `PAT=false`.
  A three-rule fixture shows it: GNU Make leaves the committed `defs.txt` and
  owlmake rebuilds it. OBA's own `check_pattern_tsvs` and
  `validate_dosdp_patterns` are put in the group by the same rule (`when:
  [patterns]` in `owlmake.yaml`). They still run under `PAT=false`, as make
  runs them, so OBA's outputs are not affected. Not fixed; see below.
- **`sssom annotate` leaves out sssom's built-in prefixes.** Annotating a file
  whose `curie_map` lacks `owl`, `rdf`, `rdfs`, `semapv` and `sssom`, sssom
  0.4.16 adds them and owlmake does not. In OBA the input comes from
  owlmake's `sssom parse`, which adds them, so the file is identical.
- **`--list-files` lists the phony `mirror-<id>` targets** (21 names that
  are never files). They show up above as absent on both sides.
- **Exit status.** A failed build exits 1 under owlmake and 2 under make.
- **`odkversion` and `config_check`** print nothing under owlmake. They are
  the generated Makefile's self-management targets, which owlmake does not
  plan by design (`SELF_MANAGEMENT` in `src/odk/makefile.rs`). They write no
  file.

## What was not run, and why

- `public_release`: it creates a GitHub release with `gh`. It is not part of
  the release build or of CI.
- OBA's other own targets, listed by `--list-targets` but not reached by
  `prepare_release` or CI: `documentation`, `oak_diff`, `oak_match`,
  `phenotype_mappings`, `prepare_oba_alignment`, `protein-matches`,
  `oba_reports`, `qqq`, `base_unsat`, `dependencies`. They need `runoak`,
  `semsql`, `j2`, `relation-graph` or `pip`. Their files are carried or
  absent on both sides in the tables.
- `docs.yml` (mkdocs) and `copilot-setup-steps.yml` are not builds.
- Both release builds ran with `MIR=true`, so each fetched its own mirrors.
  The SwissLipids mirror is answered by a live SPARQL endpoint. Every
  download came out identical, so this did not affect the comparison, but it
  rests on upstream not having moved between the two runs.

## For the owner to decide

- **Files where ROBOT disagrees with itself** (`release-diff.md` and the
  three seed lists): owlmake writes one of the orders ROBOT writes, and for
  the release diff it writes exactly what ROBOT writes when run on its own.
  There is no single right byte sequence to match. Should owlmake do anything
  here, or should a comparison treat these files as order-insensitive?
- **The `PAT` group by name:** should `PAT=false` keep every rule that only
  `ifeq ($(PAT),true)` defines, as `MIR=false` and `BRI=false` keep theirs?
  That would make `patterns` a kept group like the others, and change what a
  `PAT=false` build of a repository with such rules does.
- **owlmake's cache directory in the tree** (`.owlmake-odk-tmp/`, about
  600 MB after a release, ignored by its own `.gitignore`): issue #172 saw it
  in the ChEBI slim too. Keep it there, or move it out of the repository?

## Per-file tables

### Release, final (this branch, `4fe29fe`)

| file | result | ODK bytes | owlmake bytes | reason |
|---|---|---:|---:|---|
| `docs/metrics.md` | carried | 140 | 140 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `oba-base.json` | identical | 56,178,355 | 56,178,355 |  |
| `oba-base.obo` | identical | 23,684,993 | 23,684,993 |  |
| `oba-base.owl` | identical | 153,807,486 | 153,807,486 |  |
| `oba-basic.json` | identical | 45,003,110 | 45,003,110 |  |
| `oba-basic.obo` | identical | 22,223,247 | 22,223,247 |  |
| `oba-basic.owl` | identical | 82,404,390 | 82,404,390 |  |
| `oba-full.json` | identical | 104,249,866 | 104,249,866 |  |
| `oba-full.obo` | identical | 44,236,108 | 44,236,108 |  |
| `oba-full.owl` | identical | 236,429,861 | 236,429,861 |  |
| `oba.json` | identical | 104,249,852 | 104,249,852 |  |
| `oba.obo` | identical | 44,236,082 | 44,236,082 |  |
| `oba.owl` | identical | 236,429,829 | 236,429,829 |  |
| `owlmake.yaml` | owlmake only | – | 30,159 | The plan, written by `om make --plan-only --regenerate` before the build. |
| `src/mappings/pato_attribute_value.csv` | absent on both | – | – | Not reached by `prepare_release` (only the `.sssom.tsv` is); neither side builds it. |
| `src/mappings/pato_attribute_value.sssom.tsv` | identical | 41,153 | 41,153 |  |
| `src/ontology/.owlmake-odk-tmp/.gitignore` | owlmake only | – | 2 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/diff-chain-in.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-base.json.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-base.obo.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-base.owl.ofn.omcache` | owlmake only | – | 2,925,290 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-basic.json.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-basic.obo.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-basic.owl.ofn.omcache` | owlmake only | – | 2,925,308 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-full.json.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-full.obo.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba.json.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba.obo.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.owlmake-binary-stamp` | owlmake only | – | 79 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/diff-chain-in.ofn` | owlmake only | – | 82,163,788 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/make-chain-in.ofn` | owlmake only | – | 476 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-base.json.ofn` | owlmake only | – | 50,553,083 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-base.obo.ofn` | owlmake only | – | 40,121,394 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-base.owl.ofn` | owlmake only | – | 50,553,080 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-basic.json.ofn` | owlmake only | – | 37,233,068 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-basic.obo.ofn` | owlmake only | – | 37,232,805 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-basic.owl.ofn` | owlmake only | – | 58,596,247 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-full.json.ofn` | owlmake only | – | 82,163,814 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-full.obo.ofn` | owlmake only | – | 68,226,324 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba.json.ofn` | owlmake only | – | 82,163,791 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba.obo.ofn` | owlmake only | – | 68,226,301 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/Makefile` | moved out (owlmake tree) | 43,669 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/components/obsoletes.owl` | identical | 61,700 | 61,700 |  |
| `src/ontology/components/synonyms.owl` | identical | 17,078 | 17,078 |  |
| `src/ontology/curation/impc-matches.txt` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/curation/protein-bioportal-matches.tsv` | carried | 164,544 | 164,544 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/curation/protein-gilda-matches.tsv` | carried | 14,404 | 14,404 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/curation/protein-oba-matches.tsv` | carried | 865 | 865 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/curation/protein-pr-matches.tsv` | carried | 29,794 | 29,794 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/debug.log` | ODK only | 87,097 | – | Written by `run-command.sh`, the `SHELL` ODK's Makefile uses under `ODK_DEBUG=yes` (set by `run.sh.conf`). Timing log of the ODK run. |
| `src/ontology/imports/merged_import.owl` | identical | 54,637,126 | 54,637,126 |  |
| `src/ontology/mirror-bfo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-chebi` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-cl` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-cob` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-go` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-goplus` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-hp` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-lipidmaps` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-mondo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-nbo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-ncbitaxon` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-ncit` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-obi` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-omo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-pato` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-po` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-pr` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-ro` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-so` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-swisslipids` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-uberon` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror/bfo.owl` | identical | 154,761 | 154,761 |  |
| `src/ontology/mirror/chebi.owl` | identical | 193,259,117 | 193,259,117 |  |
| `src/ontology/mirror/cl.owl` | identical | 20,229,759 | 20,229,759 |  |
| `src/ontology/mirror/cob.owl` | identical | 21,971 | 21,971 |  |
| `src/ontology/mirror/go.owl` | identical | 129,908,494 | 129,908,494 |  |
| `src/ontology/mirror/goplus.owl` | identical | 160,831,622 | 160,831,622 |  |
| `src/ontology/mirror/hp.owl` | **different** | 48,548,333 | 48,570,212 | **owlmake defect, not fixed.** `robot convert` of the same download (`tmp/hp-download.owl`, identical on both sides): HP_0000871 has an annotated `owl:equivalentClass` and a `rdfs:subClassOf` to one anonymous class expression, which the source document holds as one blank node. OWLAPI writes both edges to that node by `rdf:nodeID` (10 such places); owlmake writes the `subClassOf` target inline. `mirror/merged.owl` contains the hp mirror. `imports/merged_import.owl`, extracted from it, is identical. First difference at byte 2934848, line 48247: ODK `        <rdfs:subClassOf rdf:nodeID="genid8959"/>` \| om `        <rdfs:subClassOf>` |
| `src/ontology/mirror/lipidmaps.owl` | identical | 12,356 | 12,356 |  |
| `src/ontology/mirror/merged.owl` | **different** | 903,670,939 | 903,692,820 | **owlmake defect, not fixed.** `robot convert` of the same download (`tmp/hp-download.owl`, identical on both sides): HP_0000871 has an annotated `owl:equivalentClass` and a `rdfs:subClassOf` to one anonymous class expression, which the source document holds as one blank node. OWLAPI writes both edges to that node by `rdf:nodeID` (10 such places); owlmake writes the `subClassOf` target inline. `mirror/merged.owl` contains the hp mirror. `imports/merged_import.owl`, extracted from it, is identical. First difference at byte 377707795, line 5874431: ODK `        <rdfs:subClassOf rdf:nodeID="genid709110"/>` \| om `        <rdfs:subClassOf>` |
| `src/ontology/mirror/mondo.owl` | identical | 240,206,702 | 240,206,702 |  |
| `src/ontology/mirror/nbo.owl` | identical | 978,019 | 978,019 |  |
| `src/ontology/mirror/ncbitaxon.owl` | identical | 40,822,297 | 40,822,297 |  |
| `src/ontology/mirror/ncit.owl` | identical | 54,377 | 54,377 |  |
| `src/ontology/mirror/obi.owl` | identical | 5,466 | 5,466 |  |
| `src/ontology/mirror/omo.owl` | identical | 111,065 | 111,065 |  |
| `src/ontology/mirror/pato.owl` | identical | 3,178,797 | 3,178,797 |  |
| `src/ontology/mirror/po.owl` | identical | 5,407,192 | 5,407,192 |  |
| `src/ontology/mirror/pr.owl` | identical | 124,902,418 | 124,902,418 |  |
| `src/ontology/mirror/ro.owl` | identical | 876,042 | 876,042 |  |
| `src/ontology/mirror/so.owl` | identical | 3,885,333 | 3,885,333 |  |
| `src/ontology/mirror/swisslipids.owl` | identical | 62,954 | 62,954 |  |
| `src/ontology/mirror/uberon.owl` | identical | 62,161,370 | 62,161,370 |  |
| `src/ontology/oba-base.db` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/oba-base.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-base.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-base.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-basic.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-basic.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-basic.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-full.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-full.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-full.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-odk.yaml` | moved out (owlmake tree) | 3,693 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/oba.Makefile` | moved out (owlmake tree) | 18,208 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/oba.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/reports/basic-report.tsv` | **different** | 7,863,519 | 7,863,519 | **owlmake defect, not fixed.** Same 95,460 rows, other order (a `GROUP BY` with `group_concat` under `--use-graphs true`). ROBOT is deterministic here: three standalone reruns of ODK's command on the same input are byte-identical to ODK's file. First difference at byte 1586, line 19: ODK `<http://purl.obolibrary.org/obo/OBA_VT0004306> "The size of a cochlear canal." ` \| om `<http://purl.obolibrary.org/obo/OBA_0005004> "The morphology of a brain ependyma." ` |
| `src/ontology/reports/oak-metrics.yml` | carried | 3,401 | 3,401 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/reports/oba-edit.obo-obo-report.tsv` | absent on both | – | – | The report on the edit file; `report_on: [oba.owl]` means `robot_reports` builds only `reports/oba.owl-obo-report.tsv`. Neither side builds it. |
| `src/ontology/reports/oba-vt-diff-simple.yaml` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/reports/oba.owl-obo-report.tsv` | identical | 829 | 829 |  |
| `src/ontology/reports/release-diff.md` | **different** | 47,706,283 | 47,704,704 | **ROBOT disagrees with itself; owlmake matches ROBOT run on its own.** The 728 differing lines are entities whose `rdfs:label` changed since the published release. ROBOT picks the label from a `Sets.newIdentityHashSet()` of the two ontologies, so which side's label comes first is identity-hash order. ODK's in-build run took the new labels; ODK's exact command rerun standalone in the same image on the same two files (three times, once with the byte-identical command line) took the old ones and wrote owlmake's file byte for byte. First difference at byte 2990, line 53: ODK `### (5Z,7E)-(3S)-26,26,26,27,27,27-hexafluoro-9,10-seco-5,7,10(19),16-cholestatetraen-23-yne-3,25-diol `https://bioregistry.io/lipidmaps:LMST03020077`` \| om `### (5z7e)-(3s)-262626272727-hexafluoro-910-seco-5710(19)16-cholestatetraen-23-yne-325-diol `https://bioregistry.io/lipidmaps:LMST03020077`` |
| `src/ontology/reports/robot-metrics.yml` | carried | 5,612 | 5,612 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/reports/validate_profile_owl2dl_oba.owl.txt` | identical | 67 | 67 |  |
| `src/ontology/tmp/all_pattern_terms.txt` | identical | 2,365,656 | 2,365,656 |  |
| `src/ontology/tmp/base_unsat.md` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/bfo-download.owl` | identical | 157,931 | 157,931 |  |
| `src/ontology/tmp/cl-download.owl` | identical | 74,743,295 | 74,743,295 |  |
| `src/ontology/tmp/cob-download.owl` | identical | 21,971 | 21,971 |  |
| `src/ontology/tmp/construct_pato_attribute.json` | identical | 218,870 | 218,870 |  |
| `src/ontology/tmp/construct_pato_attribute.ttl` | **different** | 77,924 | 77,924 | **owlmake defect, not fixed.** Turtle written from a `CONSTRUCT` whose pattern opens with `?parent rdfs:subClassOf+ PATO:0000001`: owlmake writes subjects and objects in another order (362 lines). ROBOT is deterministic here (three reruns identical to ODK's file). An intermediate: the `.json` and `.sssom.tsv` made from it are identical. First difference at byte 1416, line 35: ODK `        skos:broadMatch  PATO:0000277 , PATO:0000274 .` \| om `        skos:broadMatch  PATO:0000274 , PATO:0000277 .` |
| `src/ontology/tmp/current-release.owl` | identical | 186,767,857 | 186,767,857 |  |
| `src/ontology/tmp/efo-dl.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/go-download.owl` | identical | 129,926,009 | 129,926,009 |  |
| `src/ontology/tmp/hp-download.owl` | identical | 48,548,325 | 48,548,325 |  |
| `src/ontology/tmp/merged-oba-edit.ofn` | absent on both | – | – | In `$(CLEANFILES)`: built, then removed by `prepare_release` on both sides. |
| `src/ontology/tmp/mirror-all.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-hp.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-mp.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-xpo.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-zp.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-bfo.owl` | identical | 154,761 | 154,761 |  |
| `src/ontology/tmp/mirror-chebi.owl` | identical | 193,259,117 | 193,259,117 |  |
| `src/ontology/tmp/mirror-cl.owl` | identical | 20,229,759 | 20,229,759 |  |
| `src/ontology/tmp/mirror-cob.owl` | identical | 21,971 | 21,971 |  |
| `src/ontology/tmp/mirror-efo.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-go.owl` | identical | 129,908,494 | 129,908,494 |  |
| `src/ontology/tmp/mirror-goplus.owl` | identical | 160,831,622 | 160,831,622 |  |
| `src/ontology/tmp/mirror-hp.owl` | **different** | 48,548,333 | 48,570,212 | **owlmake defect, not fixed.** `robot convert` of the same download (`tmp/hp-download.owl`, identical on both sides): HP_0000871 has an annotated `owl:equivalentClass` and a `rdfs:subClassOf` to one anonymous class expression, which the source document holds as one blank node. OWLAPI writes both edges to that node by `rdf:nodeID` (10 such places); owlmake writes the `subClassOf` target inline. `mirror/merged.owl` contains the hp mirror. `imports/merged_import.owl`, extracted from it, is identical. First difference at byte 2934848, line 48247: ODK `        <rdfs:subClassOf rdf:nodeID="genid8959"/>` \| om `        <rdfs:subClassOf>` |
| `src/ontology/tmp/mirror-mondo.owl` | identical | 240,206,702 | 240,206,702 |  |
| `src/ontology/tmp/mirror-nbo.owl` | identical | 978,019 | 978,019 |  |
| `src/ontology/tmp/mirror-ncbitaxon.owl` | identical | 40,822,297 | 40,822,297 |  |
| `src/ontology/tmp/mirror-ncit.owl` | identical | 54,377 | 54,377 |  |
| `src/ontology/tmp/mirror-omo.owl` | identical | 111,065 | 111,065 |  |
| `src/ontology/tmp/mirror-pato.owl` | identical | 3,178,797 | 3,178,797 |  |
| `src/ontology/tmp/mirror-po.owl` | identical | 5,407,192 | 5,407,192 |  |
| `src/ontology/tmp/mirror-pr.owl` | identical | 124,902,418 | 124,902,418 |  |
| `src/ontology/tmp/mirror-ro.owl` | identical | 876,042 | 876,042 |  |
| `src/ontology/tmp/mirror-so.owl` | identical | 3,885,333 | 3,885,333 |  |
| `src/ontology/tmp/mirror-uberon.owl` | identical | 62,161,370 | 62,161,370 |  |
| `src/ontology/tmp/mirror-vt.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mondo-download.owl` | identical | 240,206,702 | 240,206,702 |  |
| `src/ontology/tmp/nbo-download.owl` | identical | 978,019 | 978,019 |  |
| `src/ontology/tmp/oba-preprocess.owl` | absent on both | – | – | In `$(CLEANFILES)`: built, then removed by `prepare_release` on both sides. |
| `src/ontology/tmp/oba.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/obi-download.owl` | identical | 10,337,462 | 10,337,462 |  |
| `src/ontology/tmp/obi_mireot_terms.txt` | identical | 99 | 99 |  |
| `src/ontology/tmp/obo.epm.json` | absent on both | – | – | The extended prefix map target; nothing in `prepare_release` reaches it on either side. |
| `src/ontology/tmp/omo-download.owl` | identical | 111,065 | 111,065 |  |
| `src/ontology/tmp/ontologyterms.txt` | **different** | 1,631,052 | 1,631,052 | **ROBOT disagrees with itself.** Same rows, other order: a `SELECT` without `ORDER BY`. Three standalone ROBOT runs of ODK's command on identical input give three different orders, none equal to ODK's in-build file. The sorted row sets of all five files (three reruns, ODK, owlmake) are identical. An intermediate: the import seed is `sort \\| uniq` of it. First difference at byte 41, line 2: ODK `http://purl.obolibrary.org/obo/OBA_2042781\r` \| om `http://purl.obolibrary.org/obo/OBA_VT4000012\r` |
| `src/ontology/tmp/pato-download.owl` | identical | 3,178,797 | 3,178,797 |  |
| `src/ontology/tmp/pato.owl` | identical | 20,899,088 | 20,899,088 |  |
| `src/ontology/tmp/pattern_owl_seed.txt` | **different** | 2,921 | 2,921 | **ROBOT disagrees with itself.** Same rows, other order: a `SELECT` without `ORDER BY`. Three standalone ROBOT runs of ODK's command on identical input give three different orders, none equal to ODK's in-build file. The sorted row sets of all five files (three reruns, ODK, owlmake) are identical. An intermediate: the import seed is `sort \\| uniq` of it. First difference at byte 6, line 2: ODK `http://www.w3.org/1999/02/22-rdf-syntax-ns#nil\r` \| om `urn:unnamed:ontology#ont1entity_homeostasis_trait.yaml\r` |
| `src/ontology/tmp/pattern_schema_checks` | identical | 0 | 0 |  |
| `src/ontology/tmp/plugins/kgcl.jar` | ODK only | 586,763 | – | ODK's `all_robot_plugins` copies ROBOT plugin jars here. owlmake's commands include what the plugins provide and load no jars (`SELF_MANAGEMENT` targets are not planned). |
| `src/ontology/tmp/plugins/odk.jar` | ODK only | 31,571 | – | ODK's `all_robot_plugins` copies ROBOT plugin jars here. owlmake's commands include what the plugins provide and load no jars (`SELF_MANAGEMENT` targets are not planned). |
| `src/ontology/tmp/plugins/sssom.jar` | ODK only | 969,638 | – | ODK's `all_robot_plugins` copies ROBOT plugin jars here. owlmake's commands include what the plugins provide and load no jars (`SELF_MANAGEMENT` targets are not planned). |
| `src/ontology/tmp/po-download.owl` | identical | 5,426,306 | 5,426,306 |  |
| `src/ontology/tmp/pre_seed.txt` | **different** | 2,424,799 | 2,424,799 | **ROBOT disagrees with itself.** Same rows, other order: a `SELECT` without `ORDER BY`. Three standalone ROBOT runs of ODK's command on identical input give three different orders, none equal to ODK's in-build file. The sorted row sets of all five files (three reruns, ODK, owlmake) are identical. An intermediate: the import seed is `sort \\| uniq` of it. First difference at byte 10, line 2: ODK `http://www.w3.org/1999/02/22-rdf-syntax-ns#nil\r` \| om `https://swisslipids.org/rdf/SLM_000500361\r` |
| `src/ontology/tmp/ro-download.owl` | identical | 876,042 | 876,042 |  |
| `src/ontology/tmp/seed.txt` | identical | 4,788,874 | 4,788,874 |  |
| `src/ontology/tmp/simple_seed.txt` | identical | 1,633,391 | 1,633,391 |  |
| `src/ontology/tmp/simple_seed.txt.tmp` | identical | 2,302 | 2,302 |  |
| `src/ontology/tmp/sl_haspart.sparql` | identical | 4,705 | 4,705 |  |
| `src/ontology/tmp/sl_haspart.ttl` | identical | 530 | 530 |  |
| `src/ontology/tmp/sl_metadata.sparql` | identical | 2,682 | 2,682 |  |
| `src/ontology/tmp/sl_metadata.ttl` | identical | 24,669 | 24,669 |  |
| `src/ontology/tmp/sl_partof.sparql` | identical | 4,704 | 4,704 |  |
| `src/ontology/tmp/sl_partof.ttl` | identical | 530 | 530 |  |
| `src/ontology/tmp/sl_subclasslipid.sparql` | identical | 2,549 | 2,549 |  |
| `src/ontology/tmp/sl_subclasslipid.ttl` | identical | 16,514 | 16,514 |  |
| `src/ontology/tmp/sl_subclassof.sparql` | identical | 2,714 | 2,714 |  |
| `src/ontology/tmp/sl_subclassof.ttl` | identical | 4,644 | 4,644 |  |
| `src/ontology/tmp/so-download.owl` | identical | 3,974,970 | 3,974,970 |  |
| `src/ontology/tmp/stamp-component-obsoletes.owl` | identical | 0 | 0 |  |
| `src/ontology/tmp/stamp-component-synonyms.owl` | identical | 0 | 0 |  |
| `src/ontology/tmp/uberon-download.owl` | identical | 96,362,958 | 96,362,958 |  |
| `src/ontology/tmp/validate.ofn` | identical | 82,163,788 | 82,163,788 |  |
| `src/ontology/tmp/vt-base.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/patterns/data/default/attribute_location.ofn` | identical | 26,785 | 26,785 |  |
| `src/patterns/data/default/attribute_location.txt` | identical | 2,118 | 2,118 |  |
| `src/patterns/data/default/attribute_location_during_activity.ofn` | identical | 12,695 | 12,695 |  |
| `src/patterns/data/default/attribute_location_during_activity.txt` | identical | 777 | 777 |  |
| `src/patterns/data/default/attribute_ratio.ofn` | identical | 6,285,874 | 6,285,874 |  |
| `src/patterns/data/default/attribute_ratio.txt` | identical | 166,388 | 166,388 |  |
| `src/patterns/data/default/chemical_role_attribute.ofn` | identical | 10,459 | 10,459 |  |
| `src/patterns/data/default/chemical_role_attribute.txt` | identical | 773 | 773 |  |
| `src/patterns/data/default/chemical_role_attribute_location.ofn` | identical | 20,250 | 20,250 |  |
| `src/patterns/data/default/chemical_role_attribute_location.txt` | identical | 1,188 | 1,188 |  |
| `src/patterns/data/default/disease_onset.ofn` | identical | 60,206 | 60,206 |  |
| `src/patterns/data/default/disease_onset.txt` | identical | 4,660 | 4,660 |  |
| `src/patterns/data/default/disease_progression.ofn` | identical | 24,491 | 24,491 |  |
| `src/patterns/data/default/disease_progression.txt` | identical | 1,494 | 1,494 |  |
| `src/patterns/data/default/entity_attribute.ofn` | identical | 6,972,937 | 6,972,937 |  |
| `src/patterns/data/default/entity_attribute.txt` | identical | 283,749 | 283,749 |  |
| `src/patterns/data/default/entity_attribute_location.ofn` | identical | 53,819,554 | 53,819,554 |  |
| `src/patterns/data/default/entity_attribute_location.txt` | identical | 1,722,242 | 1,722,242 |  |
| `src/patterns/data/default/entity_attribute_part_of.ofn` | identical | 3,879,876 | 3,879,876 |  |
| `src/patterns/data/default/entity_attribute_part_of.txt` | identical | 277,816 | 277,816 |  |
| `src/patterns/data/default/entity_homeostasis_trait.ofn` | identical | 21,708 | 21,708 |  |
| `src/patterns/data/default/entity_homeostasis_trait.txt` | identical | 1,556 | 1,556 |  |
| `src/patterns/data/default/entity_response_quality_in_location.ofn` | identical | 2,655 | 2,655 |  |
| `src/patterns/data/default/entity_response_quality_in_location.txt` | identical | 345 | 345 |  |
| `src/patterns/data/default/gene_expression_in_location.ofn` | identical | 3,600 | 3,600 |  |
| `src/patterns/data/default/gene_expression_in_location.txt` | identical | 345 | 345 |  |
| `src/patterns/data/default/gene_expression_trait.ofn` | identical | 10,249 | 10,249 |  |
| `src/patterns/data/default/gene_expression_trait.txt` | identical | 605 | 605 |  |
| `src/patterns/data/default/process_attribute_location.ofn` | identical | 6,989 | 6,989 |  |
| `src/patterns/data/default/process_attribute_location.txt` | identical | 564 | 564 |  |
| `src/patterns/data/default/response_to_chemical_stimulus_trait.ofn` | identical | 170,911 | 170,911 |  |
| `src/patterns/data/default/response_to_chemical_stimulus_trait.txt` | identical | 10,640 | 10,640 |  |
| `src/patterns/data/default/response_to_chemical_with_role_stimulus.ofn` | identical | 68,672 | 68,672 |  |
| `src/patterns/data/default/response_to_chemical_with_role_stimulus.txt` | identical | 4,041 | 4,041 |  |
| `src/patterns/definitions.owl` | identical | 68,788,151 | 68,788,151 |  |
| `src/patterns/pattern.owl` | identical | 43,456 | 43,456 |  |

<details><summary>Release, first measurement (dev <code>3de70e6</code>)</summary>

| file | result | ODK bytes | owlmake bytes | reason |
|---|---|---:|---:|---|
| `docs/metrics.md` | carried | 140 | 140 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `oba-base.json` | **different** | 56,178,355 | 56,178,530 | **Fixed on this branch (0e86385).** Built in the release stage from the second generation of `definitions.owl` (labels from the refreshed import), while `oba-full.owl` was built in `test` from the first. First difference at byte 991652, line 29523: ODK `      "lbl" : "enterocyte amount",` \| om `      "lbl" : "mature enterocyte amount",` |
| `oba-base.obo` | **different** | 23,684,993 | 23,685,175 | **Fixed on this branch (0e86385).** Built in the release stage from the second generation of `definitions.owl` (labels from the refreshed import), while `oba-full.owl` was built in `test` from the first. First difference at byte 687783, line 17540: ODK `name: enterocyte amount` \| om `name: mature enterocyte amount` |
| `oba-base.owl` | **different** | 153,807,486 | 153,807,813 | **Fixed on this branch (0e86385).** Built in the release stage from the second generation of `definitions.owl` (labels from the refreshed import), while `oba-full.owl` was built in `test` from the first. First difference at byte 3760769, line 75083: ODK `        <obo:IAO_0000115>The amount of a enterocyte.</obo:IAO_0000115>` \| om `        <obo:IAO_0000115>The amount of a mature enterocyte.</obo:IAO_0000115>` |
| `oba-basic.json` | **different** | 45,003,110 | 45,003,285 | **Fixed on this branch (0e86385).** Built in the release stage from the second generation of `definitions.owl` (labels from the refreshed import), while `oba-full.owl` was built in `test` from the first. First difference at byte 823497, line 23949: ODK `      "lbl" : "enterocyte amount",` \| om `      "lbl" : "mature enterocyte amount",` |
| `oba-basic.obo` | **different** | 22,223,247 | 22,223,429 | **Fixed on this branch (0e86385).** Built in the release stage from the second generation of `definitions.owl` (labels from the refreshed import), while `oba-full.owl` was built in `test` from the first. First difference at byte 509677, line 12404: ODK `name: enterocyte amount` \| om `name: mature enterocyte amount` |
| `oba-basic.owl` | **different** | 82,404,390 | 82,404,717 | **Fixed on this branch (0e86385).** Built in the release stage from the second generation of `definitions.owl` (labels from the refreshed import), while `oba-full.owl` was built in `test` from the first. First difference at byte 2108971, line 37788: ODK `        <obo:IAO_0000115>The amount of a enterocyte.</obo:IAO_0000115>` \| om `        <obo:IAO_0000115>The amount of a mature enterocyte.</obo:IAO_0000115>` |
| `oba-full.json` | identical | 104,249,866 | 104,249,866 |  |
| `oba-full.obo` | identical | 44,236,108 | 44,236,108 |  |
| `oba-full.owl` | identical | 236,429,861 | 236,429,861 |  |
| `oba.json` | identical | 104,249,852 | 104,249,852 |  |
| `oba.obo` | identical | 44,236,082 | 44,236,082 |  |
| `oba.owl` | identical | 236,429,829 | 236,429,829 |  |
| `owlmake.yaml` | owlmake only | – | 30,159 | The plan, written by `om make --plan-only --regenerate` before the build. |
| `src/mappings/pato_attribute_value.csv` | absent on both | – | – | Not reached by `prepare_release` (only the `.sssom.tsv` is); neither side builds it. |
| `src/mappings/pato_attribute_value.sssom.tsv` | **different** | 41,153 | 41,151 | **Fixed on this branch (4fe29fe).** `# mapping_date: 2026-12-19` against sssom's `'2026-12-19'`. First difference at byte 404, line 10: ODK `# mapping_date: '2026-12-19'` \| om `# mapping_date: 2026-12-19` |
| `src/ontology/.owlmake-odk-tmp/.gitignore` | owlmake only | – | 2 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/diff-chain-in.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-base.json.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-base.obo.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-base.owl.ofn.omcache` | owlmake only | – | 2,925,290 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-basic.json.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-basic.obo.ofn.omcache` | owlmake only | – | 705 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-basic.owl.ofn.omcache` | owlmake only | – | 2,925,308 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-full.json.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-full.obo.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba.json.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba.obo.ofn.omcache` | owlmake only | – | 857 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/.owlmake-binary-stamp` | owlmake only | – | 82 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/diff-chain-in.ofn` | owlmake only | – | 82,163,788 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/make-chain-in.ofn` | owlmake only | – | 476 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-base.json.ofn` | owlmake only | – | 50,553,281 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-base.obo.ofn` | owlmake only | – | 40,121,592 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-base.owl.ofn` | owlmake only | – | 50,553,278 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-basic.json.ofn` | owlmake only | – | 37,233,266 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-basic.obo.ofn` | owlmake only | – | 37,233,003 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-basic.owl.ofn` | owlmake only | – | 58,596,445 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-full.json.ofn` | owlmake only | – | 82,163,814 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba-full.obo.ofn` | owlmake only | – | 68,226,324 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba.json.ofn` | owlmake only | – | 82,163,791 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/.owlmake-odk-tmp/oba.obo.ofn` | owlmake only | – | 68,226,301 | owlmake's cache directory (`.ofn` copies of step inputs and their index, with its own `.gitignore`); not a build output. |
| `src/ontology/Makefile` | moved out (owlmake tree) | 43,669 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/components/obsoletes.owl` | identical | 61,700 | 61,700 |  |
| `src/ontology/components/synonyms.owl` | identical | 17,078 | 17,078 |  |
| `src/ontology/curation/impc-matches.txt` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/curation/protein-bioportal-matches.tsv` | carried | 164,544 | 164,544 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/curation/protein-gilda-matches.tsv` | carried | 14,404 | 14,404 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/curation/protein-oba-matches.tsv` | carried | 865 | 865 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/curation/protein-pr-matches.tsv` | carried | 29,794 | 29,794 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/debug.log` | ODK only | 87,097 | – | Written by `run-command.sh`, the `SHELL` ODK's Makefile uses under `ODK_DEBUG=yes` (set by `run.sh.conf`). Timing log of the ODK run. |
| `src/ontology/imports/merged_import.owl` | identical | 54,637,126 | 54,637,126 |  |
| `src/ontology/mirror-bfo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-chebi` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-cl` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-cob` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-go` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-goplus` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-hp` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-lipidmaps` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-mondo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-nbo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-ncbitaxon` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-ncit` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-obi` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-omo` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-pato` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-po` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-pr` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-ro` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-so` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-swisslipids` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror-uberon` | absent on both | – | – | `--list-files` names the phony `mirror-<id>` target as a file; no file of that name is written by either side (both write `tmp/mirror-<id>.owl` and `mirror/<id>.owl`, compared under those names). |
| `src/ontology/mirror/bfo.owl` | identical | 154,761 | 154,761 |  |
| `src/ontology/mirror/chebi.owl` | identical | 193,259,117 | 193,259,117 |  |
| `src/ontology/mirror/cl.owl` | identical | 20,229,759 | 20,229,759 |  |
| `src/ontology/mirror/cob.owl` | identical | 21,971 | 21,971 |  |
| `src/ontology/mirror/go.owl` | identical | 129,908,494 | 129,908,494 |  |
| `src/ontology/mirror/goplus.owl` | identical | 160,831,622 | 160,831,622 |  |
| `src/ontology/mirror/hp.owl` | **different** | 48,548,333 | 48,570,212 | **owlmake defect, not fixed.** `robot convert` of the same download (`tmp/hp-download.owl`, identical on both sides): HP_0000871 has an annotated `owl:equivalentClass` and a `rdfs:subClassOf` to one anonymous class expression, which the source document holds as one blank node. OWLAPI writes both edges to that node by `rdf:nodeID` (10 such places); owlmake writes the `subClassOf` target inline. `mirror/merged.owl` contains the hp mirror. `imports/merged_import.owl`, extracted from it, is identical. First difference at byte 2934848, line 48247: ODK `        <rdfs:subClassOf rdf:nodeID="genid8959"/>` \| om `        <rdfs:subClassOf>` |
| `src/ontology/mirror/lipidmaps.owl` | identical | 12,356 | 12,356 |  |
| `src/ontology/mirror/merged.owl` | **different** | 903,670,939 | 903,692,820 | **owlmake defect, not fixed.** `robot convert` of the same download (`tmp/hp-download.owl`, identical on both sides): HP_0000871 has an annotated `owl:equivalentClass` and a `rdfs:subClassOf` to one anonymous class expression, which the source document holds as one blank node. OWLAPI writes both edges to that node by `rdf:nodeID` (10 such places); owlmake writes the `subClassOf` target inline. `mirror/merged.owl` contains the hp mirror. `imports/merged_import.owl`, extracted from it, is identical. First difference at byte 377707795, line 5874431: ODK `        <rdfs:subClassOf rdf:nodeID="genid709110"/>` \| om `        <rdfs:subClassOf>` |
| `src/ontology/mirror/mondo.owl` | identical | 240,206,702 | 240,206,702 |  |
| `src/ontology/mirror/nbo.owl` | identical | 978,019 | 978,019 |  |
| `src/ontology/mirror/ncbitaxon.owl` | identical | 40,822,297 | 40,822,297 |  |
| `src/ontology/mirror/ncit.owl` | identical | 54,377 | 54,377 |  |
| `src/ontology/mirror/obi.owl` | identical | 5,466 | 5,466 |  |
| `src/ontology/mirror/omo.owl` | identical | 111,065 | 111,065 |  |
| `src/ontology/mirror/pato.owl` | identical | 3,178,797 | 3,178,797 |  |
| `src/ontology/mirror/po.owl` | identical | 5,407,192 | 5,407,192 |  |
| `src/ontology/mirror/pr.owl` | identical | 124,902,418 | 124,902,418 |  |
| `src/ontology/mirror/ro.owl` | identical | 876,042 | 876,042 |  |
| `src/ontology/mirror/so.owl` | identical | 3,885,333 | 3,885,333 |  |
| `src/ontology/mirror/swisslipids.owl` | identical | 62,954 | 62,954 |  |
| `src/ontology/mirror/uberon.owl` | identical | 62,161,370 | 62,161,370 |  |
| `src/ontology/oba-base.db` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/oba-base.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-base.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-base.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-basic.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-basic.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-basic.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-full.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-full.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-full.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba-odk.yaml` | moved out (owlmake tree) | 3,693 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/oba.Makefile` | moved out (owlmake tree) | 18,208 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/oba.json` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba.obo` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/oba.owl` | absent on both | – | – | `prepare_release` removes `$(CLEANFILES)` from `src/ontology` on both sides after copying the release files to the repository root, where they are compared. |
| `src/ontology/reports/basic-report.tsv` | **different** | 7,863,519 | 7,863,519 | **owlmake defect, not fixed.** Same 95,460 rows, other order (a `GROUP BY` with `group_concat` under `--use-graphs true`). ROBOT is deterministic here: three standalone reruns of ODK's command on the same input are byte-identical to ODK's file. First difference at byte 1586, line 19: ODK `<http://purl.obolibrary.org/obo/OBA_VT0004306> "The size of a cochlear canal." ` \| om `<http://purl.obolibrary.org/obo/OBA_0005004> "The morphology of a brain ependyma." ` |
| `src/ontology/reports/oak-metrics.yml` | carried | 3,401 | 3,401 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/reports/oba-edit.obo-obo-report.tsv` | absent on both | – | – | The report on the edit file; `report_on: [oba.owl]` means `robot_reports` builds only `reports/oba.owl-obo-report.tsv`. Neither side builds it. |
| `src/ontology/reports/oba-vt-diff-simple.yaml` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/reports/oba.owl-obo-report.tsv` | identical | 829 | 829 |  |
| `src/ontology/reports/release-diff.md` | **different** | 47,706,283 | 47,704,704 | **ROBOT disagrees with itself; owlmake matches ROBOT run on its own.** The 728 differing lines are entities whose `rdfs:label` changed since the published release. ROBOT picks the label from a `Sets.newIdentityHashSet()` of the two ontologies, so which side's label comes first is identity-hash order. ODK's in-build run took the new labels; ODK's exact command rerun standalone in the same image on the same two files (three times, once with the byte-identical command line) took the old ones and wrote owlmake's file byte for byte. First difference at byte 2990, line 53: ODK `### (5Z,7E)-(3S)-26,26,26,27,27,27-hexafluoro-9,10-seco-5,7,10(19),16-cholestatetraen-23-yne-3,25-diol `https://bioregistry.io/lipidmaps:LMST03020077`` \| om `### (5z7e)-(3s)-262626272727-hexafluoro-910-seco-5710(19)16-cholestatetraen-23-yne-325-diol `https://bioregistry.io/lipidmaps:LMST03020077`` |
| `src/ontology/reports/robot-metrics.yml` | carried | 5,612 | 5,612 | Committed; no target of `prepare_release` reaches it, so both sides carry the checked-out bytes. |
| `src/ontology/reports/validate_profile_owl2dl_oba.owl.txt` | identical | 67 | 67 |  |
| `src/ontology/tmp/all_pattern_terms.txt` | identical | 2,365,656 | 2,365,656 |  |
| `src/ontology/tmp/base_unsat.md` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/bfo-download.owl` | identical | 157,931 | 157,931 |  |
| `src/ontology/tmp/cl-download.owl` | identical | 74,743,295 | 74,743,295 |  |
| `src/ontology/tmp/cob-download.owl` | identical | 21,971 | 21,971 |  |
| `src/ontology/tmp/construct_pato_attribute.json` | identical | 218,870 | 218,870 |  |
| `src/ontology/tmp/construct_pato_attribute.ttl` | **different** | 77,924 | 77,924 | **owlmake defect, not fixed.** Turtle written from a `CONSTRUCT` whose pattern opens with `?parent rdfs:subClassOf+ PATO:0000001`: owlmake writes subjects and objects in another order (362 lines). ROBOT is deterministic here (three reruns identical to ODK's file). An intermediate: the `.json` and `.sssom.tsv` made from it are identical. First difference at byte 1416, line 35: ODK `        skos:broadMatch  PATO:0000277 , PATO:0000274 .` \| om `        skos:broadMatch  PATO:0000274 , PATO:0000277 .` |
| `src/ontology/tmp/current-release.owl` | identical | 186,767,857 | 186,767,857 |  |
| `src/ontology/tmp/efo-dl.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/go-download.owl` | identical | 129,926,009 | 129,926,009 |  |
| `src/ontology/tmp/hp-download.owl` | identical | 48,548,325 | 48,548,325 |  |
| `src/ontology/tmp/merged-oba-edit.ofn` | absent on both | – | – | In `$(CLEANFILES)`: built, then removed by `prepare_release` on both sides. |
| `src/ontology/tmp/mirror-all.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-hp.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-mp.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-xpo.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-base-zp.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-bfo.owl` | identical | 154,761 | 154,761 |  |
| `src/ontology/tmp/mirror-chebi.owl` | identical | 193,259,117 | 193,259,117 |  |
| `src/ontology/tmp/mirror-cl.owl` | identical | 20,229,759 | 20,229,759 |  |
| `src/ontology/tmp/mirror-cob.owl` | identical | 21,971 | 21,971 |  |
| `src/ontology/tmp/mirror-efo.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mirror-go.owl` | identical | 129,908,494 | 129,908,494 |  |
| `src/ontology/tmp/mirror-goplus.owl` | identical | 160,831,622 | 160,831,622 |  |
| `src/ontology/tmp/mirror-hp.owl` | **different** | 48,548,333 | 48,570,212 | **owlmake defect, not fixed.** `robot convert` of the same download (`tmp/hp-download.owl`, identical on both sides): HP_0000871 has an annotated `owl:equivalentClass` and a `rdfs:subClassOf` to one anonymous class expression, which the source document holds as one blank node. OWLAPI writes both edges to that node by `rdf:nodeID` (10 such places); owlmake writes the `subClassOf` target inline. `mirror/merged.owl` contains the hp mirror. `imports/merged_import.owl`, extracted from it, is identical. First difference at byte 2934848, line 48247: ODK `        <rdfs:subClassOf rdf:nodeID="genid8959"/>` \| om `        <rdfs:subClassOf>` |
| `src/ontology/tmp/mirror-mondo.owl` | identical | 240,206,702 | 240,206,702 |  |
| `src/ontology/tmp/mirror-nbo.owl` | identical | 978,019 | 978,019 |  |
| `src/ontology/tmp/mirror-ncbitaxon.owl` | identical | 40,822,297 | 40,822,297 |  |
| `src/ontology/tmp/mirror-ncit.owl` | identical | 54,377 | 54,377 |  |
| `src/ontology/tmp/mirror-omo.owl` | identical | 111,065 | 111,065 |  |
| `src/ontology/tmp/mirror-pato.owl` | identical | 3,178,797 | 3,178,797 |  |
| `src/ontology/tmp/mirror-po.owl` | identical | 5,407,192 | 5,407,192 |  |
| `src/ontology/tmp/mirror-pr.owl` | identical | 124,902,418 | 124,902,418 |  |
| `src/ontology/tmp/mirror-ro.owl` | identical | 876,042 | 876,042 |  |
| `src/ontology/tmp/mirror-so.owl` | identical | 3,885,333 | 3,885,333 |  |
| `src/ontology/tmp/mirror-uberon.owl` | identical | 62,161,370 | 62,161,370 |  |
| `src/ontology/tmp/mirror-vt.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/mondo-download.owl` | identical | 240,206,702 | 240,206,702 |  |
| `src/ontology/tmp/nbo-download.owl` | identical | 978,019 | 978,019 |  |
| `src/ontology/tmp/oba-preprocess.owl` | absent on both | – | – | In `$(CLEANFILES)`: built, then removed by `prepare_release` on both sides. |
| `src/ontology/tmp/oba.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/ontology/tmp/obi-download.owl` | identical | 10,337,462 | 10,337,462 |  |
| `src/ontology/tmp/obi_mireot_terms.txt` | identical | 99 | 99 |  |
| `src/ontology/tmp/obo.epm.json` | absent on both | – | – | The extended prefix map target; nothing in `prepare_release` reaches it on either side. |
| `src/ontology/tmp/omo-download.owl` | identical | 111,065 | 111,065 |  |
| `src/ontology/tmp/ontologyterms.txt` | **different** | 1,631,052 | 1,631,052 | **ROBOT disagrees with itself.** Same rows, other order: a `SELECT` without `ORDER BY`. Three standalone ROBOT runs of ODK's command on identical input give three different orders, none equal to ODK's in-build file. The sorted row sets of all five files (three reruns, ODK, owlmake) are identical. An intermediate: the import seed is `sort \\| uniq` of it. First difference at byte 41, line 2: ODK `http://purl.obolibrary.org/obo/OBA_2042781\r` \| om `http://purl.obolibrary.org/obo/OBA_VT4000012\r` |
| `src/ontology/tmp/pato-download.owl` | identical | 3,178,797 | 3,178,797 |  |
| `src/ontology/tmp/pato.owl` | identical | 20,899,088 | 20,899,088 |  |
| `src/ontology/tmp/pattern_owl_seed.txt` | **different** | 2,921 | 2,921 | **ROBOT disagrees with itself.** Same rows, other order: a `SELECT` without `ORDER BY`. Three standalone ROBOT runs of ODK's command on identical input give three different orders, none equal to ODK's in-build file. The sorted row sets of all five files (three reruns, ODK, owlmake) are identical. An intermediate: the import seed is `sort \\| uniq` of it. First difference at byte 6, line 2: ODK `http://www.w3.org/1999/02/22-rdf-syntax-ns#nil\r` \| om `urn:unnamed:ontology#ont1entity_homeostasis_trait.yaml\r` |
| `src/ontology/tmp/pattern_schema_checks` | identical | 0 | 0 |  |
| `src/ontology/tmp/plugins/kgcl.jar` | ODK only | 586,763 | – | ODK's `all_robot_plugins` copies ROBOT plugin jars here. owlmake's commands include what the plugins provide and load no jars (`SELF_MANAGEMENT` targets are not planned). |
| `src/ontology/tmp/plugins/odk.jar` | ODK only | 31,571 | – | ODK's `all_robot_plugins` copies ROBOT plugin jars here. owlmake's commands include what the plugins provide and load no jars (`SELF_MANAGEMENT` targets are not planned). |
| `src/ontology/tmp/plugins/sssom.jar` | ODK only | 969,638 | – | ODK's `all_robot_plugins` copies ROBOT plugin jars here. owlmake's commands include what the plugins provide and load no jars (`SELF_MANAGEMENT` targets are not planned). |
| `src/ontology/tmp/po-download.owl` | identical | 5,426,306 | 5,426,306 |  |
| `src/ontology/tmp/pre_seed.txt` | **different** | 2,424,799 | 2,424,799 | **ROBOT disagrees with itself.** Same rows, other order: a `SELECT` without `ORDER BY`. Three standalone ROBOT runs of ODK's command on identical input give three different orders, none equal to ODK's in-build file. The sorted row sets of all five files (three reruns, ODK, owlmake) are identical. An intermediate: the import seed is `sort \\| uniq` of it. First difference at byte 10, line 2: ODK `http://www.w3.org/1999/02/22-rdf-syntax-ns#nil\r` \| om `https://swisslipids.org/rdf/SLM_000500361\r` |
| `src/ontology/tmp/ro-download.owl` | identical | 876,042 | 876,042 |  |
| `src/ontology/tmp/seed.txt` | identical | 4,788,874 | 4,788,874 |  |
| `src/ontology/tmp/simple_seed.txt` | identical | 1,633,391 | 1,633,391 |  |
| `src/ontology/tmp/simple_seed.txt.tmp` | identical | 2,302 | 2,302 |  |
| `src/ontology/tmp/sl_haspart.sparql` | identical | 4,705 | 4,705 |  |
| `src/ontology/tmp/sl_haspart.ttl` | identical | 530 | 530 |  |
| `src/ontology/tmp/sl_metadata.sparql` | identical | 2,682 | 2,682 |  |
| `src/ontology/tmp/sl_metadata.ttl` | identical | 24,669 | 24,669 |  |
| `src/ontology/tmp/sl_partof.sparql` | identical | 4,704 | 4,704 |  |
| `src/ontology/tmp/sl_partof.ttl` | identical | 530 | 530 |  |
| `src/ontology/tmp/sl_subclasslipid.sparql` | identical | 2,549 | 2,549 |  |
| `src/ontology/tmp/sl_subclasslipid.ttl` | identical | 16,514 | 16,514 |  |
| `src/ontology/tmp/sl_subclassof.sparql` | identical | 2,714 | 2,714 |  |
| `src/ontology/tmp/sl_subclassof.ttl` | identical | 4,644 | 4,644 |  |
| `src/ontology/tmp/so-download.owl` | identical | 3,974,970 | 3,974,970 |  |
| `src/ontology/tmp/stamp-component-obsoletes.owl` | identical | 0 | 0 |  |
| `src/ontology/tmp/stamp-component-synonyms.owl` | identical | 0 | 0 |  |
| `src/ontology/tmp/uberon-download.owl` | identical | 96,362,958 | 96,362,958 |  |
| `src/ontology/tmp/validate.ofn` | identical | 82,163,788 | 82,163,788 |  |
| `src/ontology/tmp/vt-base.owl` | absent on both | – | – | A target of OBA's own alignment, metrics or matching pipelines (`oak_diff`, `oak_match`, `phenotype_mappings`, `documentation`, `base_unsat`), not reached by `prepare_release`; neither side builds it. |
| `src/patterns/data/default/attribute_location.ofn` | identical | 26,785 | 26,785 |  |
| `src/patterns/data/default/attribute_location.txt` | identical | 2,118 | 2,118 |  |
| `src/patterns/data/default/attribute_location_during_activity.ofn` | identical | 12,695 | 12,695 |  |
| `src/patterns/data/default/attribute_location_during_activity.txt` | identical | 777 | 777 |  |
| `src/patterns/data/default/attribute_ratio.ofn` | identical | 6,285,874 | 6,285,874 |  |
| `src/patterns/data/default/attribute_ratio.txt` | identical | 166,388 | 166,388 |  |
| `src/patterns/data/default/chemical_role_attribute.ofn` | identical | 10,459 | 10,459 |  |
| `src/patterns/data/default/chemical_role_attribute.txt` | identical | 773 | 773 |  |
| `src/patterns/data/default/chemical_role_attribute_location.ofn` | identical | 20,250 | 20,250 |  |
| `src/patterns/data/default/chemical_role_attribute_location.txt` | identical | 1,188 | 1,188 |  |
| `src/patterns/data/default/disease_onset.ofn` | identical | 60,206 | 60,206 |  |
| `src/patterns/data/default/disease_onset.txt` | identical | 4,660 | 4,660 |  |
| `src/patterns/data/default/disease_progression.ofn` | identical | 24,491 | 24,491 |  |
| `src/patterns/data/default/disease_progression.txt` | identical | 1,494 | 1,494 |  |
| `src/patterns/data/default/entity_attribute.ofn` | **different** | 6,972,937 | 6,973,033 | **Fixed on this branch (0e86385).** As `definitions.owl`: a filler's label from the refreshed import. First difference at byte 1974232, line 17007: ODK `# Class: <http://purl.obolibrary.org/obo/OBA_0003477> (enterocyte amount)` \| om `# Class: <http://purl.obolibrary.org/obo/OBA_0003477> (mature enterocyte amount)` |
| `src/patterns/data/default/entity_attribute.txt` | identical | 283,749 | 283,749 |  |
| `src/patterns/data/default/entity_attribute_location.ofn` | **different** | 53,819,554 | 53,819,593 | **Fixed on this branch (0e86385).** As `definitions.owl`: a filler's label from the refreshed import. First difference at byte 53574740, line 285884: ODK `AnnotationAssertion(Annotation(<http://www.geneontology.org/formats/oboInOwl#hasDbXref> "AUTO:patterns/patterns/entity_attribute_location"^^xsd:string) <http...` \| om `AnnotationAssertion(Annotation(<http://www.geneontology.org/formats/oboInOwl#hasDbXref> "AUTO:patterns/patterns/entity_attribute_location"^^xsd:string) <http...` |
| `src/patterns/data/default/entity_attribute_location.txt` | **different** | 1,722,242 | 1,722,242 | **Fixed on this branch (3ae5fc2).** Same 26,195 terms; three adjacent pairs in another order. Each pair has one Java String hash, and owlmake sorted a hash collision alphabetically where the set keeps insertion order. First difference at byte 558832, line 13033: ODK `http://purl.obolibrary.org/obo/PR_Q9UL46` \| om `http://purl.obolibrary.org/obo/PR_Q9UKS6` |
| `src/patterns/data/default/entity_attribute_part_of.ofn` | **different** | 3,879,876 | 3,879,952 | **Fixed on this branch (0e86385).** As `definitions.owl`: a filler's label from the refreshed import. First difference at byte 1168413, line 11285: ODK `# Class: <http://purl.obolibrary.org/obo/OBA_0005379> (kidney granular cell morphology)` \| om `# Class: <http://purl.obolibrary.org/obo/OBA_0005379> (juxtaglomerular granular cell morphology)` |
| `src/patterns/data/default/entity_attribute_part_of.txt` | identical | 277,816 | 277,816 |  |
| `src/patterns/data/default/entity_homeostasis_trait.ofn` | identical | 21,708 | 21,708 |  |
| `src/patterns/data/default/entity_homeostasis_trait.txt` | identical | 1,556 | 1,556 |  |
| `src/patterns/data/default/entity_response_quality_in_location.ofn` | identical | 2,655 | 2,655 |  |
| `src/patterns/data/default/entity_response_quality_in_location.txt` | identical | 345 | 345 |  |
| `src/patterns/data/default/gene_expression_in_location.ofn` | identical | 3,600 | 3,600 |  |
| `src/patterns/data/default/gene_expression_in_location.txt` | identical | 345 | 345 |  |
| `src/patterns/data/default/gene_expression_trait.ofn` | identical | 10,249 | 10,249 |  |
| `src/patterns/data/default/gene_expression_trait.txt` | identical | 605 | 605 |  |
| `src/patterns/data/default/process_attribute_location.ofn` | identical | 6,989 | 6,989 |  |
| `src/patterns/data/default/process_attribute_location.txt` | identical | 564 | 564 |  |
| `src/patterns/data/default/response_to_chemical_stimulus_trait.ofn` | identical | 170,911 | 170,911 |  |
| `src/patterns/data/default/response_to_chemical_stimulus_trait.txt` | identical | 10,640 | 10,640 |  |
| `src/patterns/data/default/response_to_chemical_with_role_stimulus.ofn` | identical | 68,672 | 68,672 |  |
| `src/patterns/data/default/response_to_chemical_with_role_stimulus.txt` | identical | 4,041 | 4,041 |  |
| `src/patterns/definitions.owl` | **different** | 68,788,151 | 68,788,349 | **Fixed on this branch (0e86385).** owlmake generated the definitions three times in the run; the last pass read CL's labels from the refreshed import (`mature enterocyte` for `enterocyte`, `interneuron (sensu lato)` for `interneuron`). ODK generates them once, inside `test`, from the committed import. First difference at byte 5076839, line 65698: ODK `# Class: <http://purl.obolibrary.org/obo/OBA_0003477> (enterocyte amount)` \| om `# Class: <http://purl.obolibrary.org/obo/OBA_0003477> (mature enterocyte amount)` |
| `src/patterns/pattern.owl` | identical | 43,456 | 43,456 |  |

</details>

<details><summary>CI QC (dev <code>3de70e6</code>)</summary>

| file | result | ODK bytes | owlmake bytes | reason |
|---|---|---:|---:|---|
| `docs/metrics.md` | carried | 140 | 140 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `owlmake.yaml` | owlmake only | – | 30,159 | The plan, written by `om make --plan-only --regenerate` before the build. |
| `src/mappings/pato_attribute_value.csv` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/mappings/pato_attribute_value.sssom.tsv` | carried | 41,153 | 41,153 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/.owlmake-odk-tmp/.gitignore` | owlmake only | – | 2 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/.omcache/merged-oba-edit.ofn.ofn.omcache` | owlmake only | – | 257 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-full.owl.ofn.omcache` | owlmake only | – | 2,918,613 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba-preprocess.owl.ofn.omcache` | owlmake only | – | 510 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/.omcache/oba.owl.ofn.omcache` | owlmake only | – | 1,079 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/.omcache/report-chain-in.ofn.omcache` | owlmake only | – | 857 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/.omcache/validate-profile-chain-in.ofn.omcache` | owlmake only | – | 570 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/.omcache/verify-chain-in.ofn.omcache` | owlmake only | – | 257 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/merged-oba-edit.ofn.ofn` | owlmake only | – | 69,048,254 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/oba-full.owl.ofn` | owlmake only | – | 138,765,066 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/oba-preprocess.owl.ofn` | owlmake only | – | 223,889 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/oba.owl.ofn` | owlmake only | – | 82,104,928 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/report-chain-in.ofn` | owlmake only | – | 82,104,928 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/validate-profile-chain-in.ofn` | owlmake only | – | 82,104,928 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/.owlmake-odk-tmp/verify-chain-in.ofn` | owlmake only | – | 54,541,655 | owlmake's working directory (cached intermediates); carries its own `.gitignore`. |
| `src/ontology/Makefile` | moved out (owlmake tree) | 43,669 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/components/obsoletes.owl` | identical | 61,700 | 61,700 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/components/synonyms.owl` | identical | 17,078 | 17,078 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/curation/impc-matches.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/curation/protein-bioportal-matches.tsv` | carried | 164,544 | 164,544 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/curation/protein-gilda-matches.tsv` | carried | 14,404 | 14,404 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/curation/protein-oba-matches.tsv` | carried | 865 | 865 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/curation/protein-pr-matches.tsv` | carried | 29,794 | 29,794 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/imports/merged_import.owl` | carried | 54,541,655 | 54,541,655 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-bfo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-chebi` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-cl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-cob` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-go` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-goplus` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-hp` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-lipidmaps` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-mondo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-nbo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-ncbitaxon` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-ncit` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-obi` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-omo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-pato` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-po` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-pr` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-ro` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-so` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-swisslipids` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror-uberon` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/bfo.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/chebi.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/cl.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/cob.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/go.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/goplus.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/hp.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/lipidmaps.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/merged.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/mondo.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/nbo.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/ncbitaxon.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/ncit.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/obi.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/omo.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/pato.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/po.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/pr.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/ro.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/so.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/swisslipids.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/mirror/uberon.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-base.db` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-base.json` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-base.obo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-base.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-basic.json` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-basic.obo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-basic.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-full.json` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-full.obo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-full.owl` | identical | 236,292,118 | 236,292,118 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba-odk.yaml` | moved out (owlmake tree) | 3,693 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/oba.Makefile` | moved out (owlmake tree) | 18,208 | – | The build configuration, moved out of the owlmake tree before building (step 3). |
| `src/ontology/oba.json` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba.obo` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/oba.owl` | identical | 236,292,086 | 236,292,086 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/reports/oak-metrics.yml` | carried | 3,401 | 3,401 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/reports/oba-edit.obo-obo-report.tsv` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/reports/oba-vt-diff-simple.yaml` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/reports/oba.owl-obo-report.tsv` | identical | 829 | 829 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/reports/release-diff.md` | carried | 26,123,505 | 26,123,505 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/reports/robot-metrics.yml` | carried | 5,612 | 5,612 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/reports/validate_profile_owl2dl_oba.owl.txt` | identical | 67 | 67 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/base_unsat.md` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/current-release.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/efo-dl.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/merged-oba-edit.ofn` | identical | 69,048,254 | 69,048,254 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/mirror-all.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/mirror-base-hp.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/mirror-base-mp.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/mirror-base-xpo.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/mirror-base-zp.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/mirror-efo.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/mirror-vt.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/oba-preprocess.owl` | identical | 223,889 | 223,889 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/oba.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/obi_mireot_terms.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/obo.epm.json` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/ontologyterms.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/pato.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/pattern_schema_checks` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/pre_seed.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/seed.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/simple_seed.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_haspart.sparql` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_haspart.ttl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_metadata.sparql` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_metadata.ttl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_partof.sparql` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_partof.ttl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_subclasslipid.sparql` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_subclasslipid.ttl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_subclassof.sparql` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/sl_subclassof.ttl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/stamp-component-obsoletes.owl` | identical | 0 | 0 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/stamp-component-synonyms.owl` | identical | 0 | 0 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/validate.ofn` | identical | 82,104,928 | 82,104,928 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/ontology/tmp/vt-base.owl` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/attribute_location.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/attribute_location.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/attribute_location_during_activity.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/attribute_location_during_activity.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/attribute_ratio.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/attribute_ratio.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/chemical_role_attribute.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/chemical_role_attribute.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/chemical_role_attribute_location.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/chemical_role_attribute_location.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/disease_onset.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/disease_onset.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/disease_progression.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/disease_progression.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_attribute.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_attribute.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_attribute_location.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_attribute_location.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_attribute_part_of.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_attribute_part_of.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_homeostasis_trait.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_homeostasis_trait.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_response_quality_in_location.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/entity_response_quality_in_location.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/gene_expression_in_location.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/gene_expression_in_location.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/gene_expression_trait.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/gene_expression_trait.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/process_attribute_location.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/process_attribute_location.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/response_to_chemical_stimulus_trait.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/response_to_chemical_stimulus_trait.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/response_to_chemical_with_role_stimulus.ofn` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/data/default/response_to_chemical_with_role_stimulus.txt` | absent on both | – | – | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/definitions.owl` | carried | 68,788,151 | 68,788,151 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |
| `src/patterns/pattern.owl` | carried | 38,248 | 38,248 | Not reached by `test IMP=false PAT=false MIR=false` on either side (a release artefact, import, mirror, pattern product, or a target of OBA's own pipelines); committed files are carried as checked out. |

</details>
