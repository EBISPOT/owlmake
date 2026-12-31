# LSDAO, built both ways

Measured on 2026-12-31 (UTC). LSDAO is NASA's Life Sciences Data Archive Ontology, `slso`, in
[nasa/LSDAO](https://github.com/nasa/LSDAO) at `830c437c`, on ODK 1.5.4 (ROBOT 1.9.7). It is the repository of #1266: its
catalog maps the ontology it imports for Dublin Core to an address of the web.

## How

As `small-odk.md` says, with the same harness (`small-odk/harness`):

- One checkout, whose files all carry one time. Every line starts from it, on an overlay.
- The reference is `make` in the image the Makefile is stamped with (`obolibrary/odkfull` v1.5.4), run twice.
- owlmake wrote its plan in a bare `ubuntu:24.04`. Then `Makefile`, `slso.Makefile`, `slso-odk.yaml`, `run.sh` and
  `run.bat` were taken out of the tree, and `om make` ran the same lines in that image, which has no ROBOT, ODK or Java.
- All runs are of one UTC day, since the files carry the day.
- Every file either side wrote is compared byte for byte. A file neither wrote is in no count.
- owlmake is `460becbf`, built with `cargo build --profile fast` (SHA-256 `a50cfdd4ba47…`).
  Other measurements ran on the same four cores at the time, so its times are no measure of its speed.

The lines are the one of `qc.yml` (`test IMP=false PAT=false MIR=false`), the one of `main.yml` (`all`), and the two a
person runs, `prepare_release` and `refresh-imports`. `refresh-imports` stops at a mirror whose address is gone, so it
was run with `-k` as well, which makes all that can be made.

Both sides were given the same downloads, from one cache that asks each address once. Five things of it are not what the
address gives a browser today:

- **UO** (`gouttegd/unit-ontology`, branch `fix-inferred-equivalences`) and **RORIO** (`w3id.org/rorio`) answer 404. The
  branch is gone (`git ls-remote` does not list it). The cache has the 404 for both, which is why the line fails.
- **CCO**, **ExO** and **FAIRterminology** are on `raw.githubusercontent.com` or a `/raw/` address of GitHub, which the
  machine may not ask. The files are the ones of those addresses, out of a shallow clone of each repository
  (`be687aea`, `2af49b67`, `af6f0767`).
- **ChEBI** (896,203,709 bytes) broke off in the proxy, was fetched with `curl -C -`, and put into the cache whole. No
  mirror was too large for the machine: ROBOT took 8.7 GB at the most, with `-Xmx9G`.

## Result

| Line | Files, ODK / owlmake | Same bytes | By chance | owlmake's | Exit, ODK / owlmake | ODK, two runs | owlmake |
|---|---|---|---|---|---|---|---|
| `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx6G' test IMP=false PAT=false MIR=false` | 12 / 12 | 10 | 2 | 0 | 0 / 0 | 66 s and 62 s, 1.1 GB | 9 s, 0.2 GB |
| `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx9G' all` | 30 / 30 | 23 | 7 | 0 | 0 / 0 | 120 s and 87 s, 1.0 GB | 14 s, 0.2 GB |
| `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx9G' prepare_release` | 28 / 28 | 20 | 8 | 0 | 0 / 0 | 114 s and 90 s, 0.7 GB | 14 s, 0.2 GB |
| `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx9G' refresh-imports` | 59 / 59 | 58 | 1 | 0 | 2 / 2 | 554 s and 721 s, 8.7 GB | 188 s, 4.2 GB |
| `make ROBOT_ENV='ROBOT_JAVA_ARGS=-Xmx9G' -k refresh-imports` | 86 / 86 | 83 | 3 | 0 | 2 / 2 | 619 s and 663 s, 7.8 GB | 193 s, 4.3 GB |

215 files over the five lines: 194 are the same bytes, and 21 differ by chance.

No file differs because of owlmake, and each line ends with make's exit status. `refresh-imports` ends with 2 on both
sides, at `mirror-uo`; under `-k`, `mirror-rorio` fails as well and all the others are made.

Make's own second run has each file that differs otherwise than its first:

| File | Line | What it is |
|---|---|---|
| `tmp/pre_seed.txt.tmp`, `tmp/ontologyterms.txt`, `reports/synonyms.tsv`, `reports/xrefs.tsv` | each that writes it | The rows of a query without `ORDER BY`, in another order. Sorted, they are the same |
| `reports/edges.tsv` | `all`, `prepare_release` | Such rows, and 175 of them name an unnamed node by a random word of each run |
| `reports/basic-report.tsv` | `prepare_release` | One cell of a `GROUP_CONCAT`, whose parts are in another order |
| `reports/slso.owl-obo-report.tsv` | `test`, `all`, `prepare_release` | The random name of an unnamed node, and either label of a term that has two |
| `slso.obo`, `slso-full.obo`, `tmp/validate.ofn` | `all`, `prepare_release` | Which of the two labels of `BFO:0000054` a comment has, `has realization` or `realized in`. owlmake's bytes are those of make's second run |
| `mirror/dcat.owl`, `tmp/mirror-dcat.owl` | `-k` | The order of the unnamed nodes of `dcat2.ttl`. Sorted, and with the numbers of those nodes left out, the lines are the same |

## What was wrong

The first run found seven faults, all of owlmake, each fixed in the pull request that adds this page, with a recorded test:

| What | Where it showed | Test |
|---|---|---|
| An import the catalog maps to an address was read as a path (#1266) | every line failed | `an_import_the_catalog_maps_to_an_address_is_read_from_there` |
| A build that emulates ODK 1.5.4 reported by the rules of ROBOT 1.9.8 | `slso.owl-obo-report.tsv` | `a_report_has_the_rules_of_the_release_it_emulates` |
| A template with bytes that are no UTF-8 (`K\xe1rm\xe1n`) was refused | `refresh-imports` stopped after 2 seconds | `text_that_is_no_utf8_is_read_with_the_replacement_character` |
| The IRI a mirror's recipe reads (`convert -I`) was not looked up in the catalog, and an ontology was not asked for as RDF/XML | `mirror/vcard.owl` had 81,622 bytes for 79,156 | `mirror-read-by-an-iri-that-the-catalog-maps`, `an_ontology_is_asked_for_as_rdf_xml` |
| What a mirror's document imports was not found by the catalog | `mirror/dcat.owl` had 3 annotation properties fewer | `mirror-whose-import-says-what-its-properties-are` |
| ROBOT 1.9.7 loses `EquivalentObjectProperties(:b ObjectInverseOf(:a))` in RDF/XML, and a build that emulates it did not | `mirror/obib.owl` had 219 bytes more | `inverses.owl` and `inverses.ttl` of `tests/fixtures/emulation` |
| A file that a module's recipe writes and does not move was removed | `imports/go_top.tmp.owl` and two more | `module-whose-recipe-writes-a-file-beside-it` |
