# The ChEBI slim: owlmake against ODK

`obophenotype/chebi_obo_slim`, measured on 30 December 2026 (UTC) and set beside the
measurement of 19 December. The measurement was ended early: [three lines](#what-was-not-measured)
of 19 December were not compared again.

## Result

**Yes, the repository can be built with owlmake today from `owlmake.yaml` alone.** With its
`Makefile` and `odk.sh` moved out of the tree, `om make all` writes the same four files as
`make all` in the repository's ODK image. Three are the same byte for byte. The fourth,
`chebi_slim.obo`, has two neighbouring lines the other way round, and ROBOT itself writes those
two in either order from one run to the next. The same holds with `MIR=false`, the readme's
other line.

Someone who switched would notice that the build takes about 2.5 minutes in place of 6 (both with
the mirror already downloaded), and needs no Docker. No defect of owlmake was found.

## The counts, then and now

Files that the lines build, compared byte for byte. "Carried" is a file that neither side wrote
in that run, so its agreement says nothing.

| Line | | Files | Identical | Different | Carried | Absent |
|---|---|---:|---:|---:|---:|---:|
| `all` | 19 Dec | 4 | 3 (4 against ODK's second run) | 1 (0) | 0 | 0 |
| | **30 Dec** | **4** | **3** | **1** | **0** | **0** |
| `all MIR=false` | 19 Dec | 4 | 4 | 0 | the download, placed there | 0 |
| | **30 Dec** | **4** | **2** | **1** | **1**, the download, placed there | **0** |

The one file that differs is `chebi_slim.obo` each time, by the same pair of lines. owlmake
wrote the same bytes on both days. ODK happened to write owlmake's order in one of its two
builds of 19 December and in neither of its two of 30 December.

| | 19 Dec | 30 Dec |
|---|---|---|
| ODK, `all` | 388 s | 646 s, with owlmake being compiled beside it |
| owlmake, `all` | 286 to 362 s, 8.9 GB | 219 s, 4.3 GB |
| ODK, `all MIR=false` | 293 s | 346 s |
| owlmake, `all MIR=false` | 230 to 250 s, 8.9 GB | 140 s, 4.3 GB |

The memory is owlmake's peak.

## The four files

| File | ODK | owlmake | |
|---|---:|---:|---|
| `mirror/chebi.owl.gz` | 67,936,036 | 67,936,036 | identical |
| `mirror/chebi.owl` | 896,203,709 | 896,203,709 | identical |
| `chebi_slim.owl` | 137,118,428 | 137,118,428 | identical |
| `chebi_slim.obo` | 40,679,466 | 40,679,466 | two lines in the other order, at line 313,387 |

## The one difference: two lines that ROBOT orders at random

CHEBI:33699 (messenger RNA) has the synonym "mRNA" twice, once from each of two sources:

```
ODK, both builds of 30 December        owlmake, and the committed file
synonym: "mRNA" RELATED [iupac]        synonym: "mRNA" RELATED [uniprot_ft]
synonym: "mRNA" RELATED [uniprot_ft]   synonym: "mRNA" RELATED [iupac]
```

On 30 December ROBOT's own `convert` was run four times in the same image on the identical
`chebi_slim.owl`. Twice it wrote ODK's file and twice owlmake's, each time byte for byte. So
there is no one right order here, and the difference is ROBOT's: it compares such lines by their
text and scope alone, and takes two that tie in the order of a hash table seeded by the clock.
That was traced on 19 December (`chebi_obo_slim/harness/Probe.java`,
`chebi_obo_slim/logs/owlapi-probe.log`). owlmake always writes the same one of the two files.

The repository's plan emulates a release (`emulate_odk_version: 1.6.1`), and owlmake's file is
one of those that release writes.

## What was measured

| | |
|---|---|
| Repository | `6c01778411a46ab912e8d03c1f9da1c83946d5fa`, the head of its default branch, the same commit as on 19 December |
| owlmake | `dev` at `5caa938aa19a6d9a19781f1b2d88fe26256ce765` (`om 0.5.0`), `cargo build --profile fast`, sha256 `d283d23559437ff4526af5e1443b24c5eacd93b2b49671bc488b5506fae8ac37`, the binary the PRO slim was measured with |
| ODK | `obolibrary/odkfull:v1.6.1`, sha256 `73364755375f…`, the image the workflow and `odk.sh` name: ROBOT 1.9.10, GNU Make 4.3 |
| Download | `chebi.owl.gz` of 17 December 2026, 67,936,036 bytes, the file of 19 December |
| Machine | 4 cores, 15 GB of memory |

ODK ran as `odk.sh` runs it, with this machine's network proxy added. owlmake ran in fresh
clones of the same commit:

```sh
om make --plan-only --regenerate
mv Makefile odk.sh ../out/
om make all                  # one clone
om make all MIR=false        # another, given the downloaded chebi.owl.gz, as ODK's was
```

The plan is the same 2,489 bytes in three clones. It was written without a switch, and
`MIR=false` was then built from it.

**What is compared.** `om make --list-targets` prints seven targets, the same with the Makefile
in the tree and without it: `all`, `clean`, `public_release` and the four files. To these is
added every file that either side wrote. A file counts as written when it is newer than the
time its own tree was checked out.

`public_release` needs a login and makes a GitHub release, so it was only asked what it would do
(`-n`, with `GHVERSION=v2026-12-30`): both sides print the same four commands. So was the bare
default goal with `MIR=false` and the mirror in place, which both call up to date.

## What was not measured

- **`all MIR=false IMP=false` with a newer `seed.txt`.** Both sides ran it and exited with 0
  (ODK 169 s, owlmake 73 s), but their files were not compared before the work was ended.
- **The bare `MIR=false` with `mirror/chebi.owl` removed**, and **`clean`.** Neither was run to
  its end on 30 December. On 19 December both matched ODK.

## What is different from 19 December

- `om make all` leaves nothing in the tree but the four files and the plan. The folder
  `.owlmake-odk-tmp/`, 583 MB on 19 December, is gone.
- The plan no longer states an ontology IRI and a reasoner that the Makefile never names.
- The plan states the ODK release it follows, 1.6.1.

The folder `chebi_obo_slim/` holds the plan, the logs and the scripts of 19 December. The full
report of that day is this file at commit 5caa938a.
