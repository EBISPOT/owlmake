# The PRO slim: owlmake against ODK

`obophenotype/pro_obo_slim`, measured on 30 December 2026 (UTC) and set beside the
measurement of 19 December.

## Result

**Yes, the repository can be built with owlmake today from `owlmake.yaml` alone.** With its
`Makefile` and `odk.sh` moved out of the tree, `om make all` writes the same seven files as
`make all` in the ODK image that `odk.sh` runs, byte for byte. Every other line that was tried
(`MIR=false`, a given release date, a changed `seed.txt`, `clean`, the bare default goal) gives
the same files too, and the two lines that make refuses are refused.

Someone who switched would notice three things: the build takes 8 minutes in place of 21, it
needs no Docker, and an `owlmake.yaml` of 58 lines stands where the `Makefile` stood. No defect
of owlmake was found.

## The counts, then and now

Files that the lines build, compared byte for byte. "Carried" is a file that neither side wrote
in that run, so its agreement says nothing.

| Line | | Written by both | Identical | Different | Carried | Absent on both |
|---|---|---:|---:|---:|---:|---:|
| `all` | 19 Dec | 7 | 7 | 0 | 0 | 0 |
| | **30 Dec** | **7** | **7** | **0** | **0** | **0** |
| A. `-W human-pr-mapping.ttl all MIR=false IMP=false TODAY=…` | 19 Dec | 3 | 3 | 0 | 4 | 0 |
| | **30 Dec** | **3** | **3** | **0** | **4** | **0** |
| B. `all MIR=false` with a new term in `seed.txt` | 19 Dec | 5 | 5 | 0 | 2 | 0 |
| | **30 Dec** | **5** | **5** | **0** | **2** | **0** |
| C. bare `make` | 19 Dec | 1 | 1 | 0 | 4 | 2 ¹ |
| | **30 Dec** | **1** | **1** | **0** | **4** | **2** ¹ |
| D. `clean` | 19 Dec | 0 | 0 | 0 | 4 | 3 ¹ |
| | **30 Dec** | **0** | **0** | **0** | **4** | **3** ¹ |
| E. `all MIR=false` in a fresh checkout | 19 Dec | 0 | 0 | 0 | 3 | 4 ² |
| | **30 Dec** | **0** | **0** | **0** | **3** | **4** ² |

¹ `clean`, which the default goal needs, removes them, on both sides.
² Both sides stop: `MIR=false` takes the download's rule away, and no mirror is there yet.

No file was written by one side only, but for `owlmake.yaml` itself.

| | 19 Dec | 30 Dec |
|---|---|---|
| ODK, `all` | 1,110 s | 1,275 s |
| owlmake, `all` | 845 to 896 s, 11.5 GB | 489 s, 6.8 GB |
| ODK / owlmake, line A | 461 s / 405 s | 538 s / 209 s |
| ODK / owlmake, line B | 780 s / 640 s | 925 s / 369 s |

The memory is owlmake's peak. ROBOT runs under the 6 GB heap that `odk.sh` gives it.

## What was measured

| | |
|---|---|
| Repository | `10e2b318dc0ba27b3e0e235804a192074a222978`, the head of its default branch. On 19 December it was 98464e6. Since then one term, `PR:000013356`, was added to `seed.txt` and the slim was released again. |
| owlmake | `dev` at `5caa938aa19a6d9a19781f1b2d88fe26256ce765` (`om 0.5.0`), `cargo build --profile fast`, sha256 `d283d23559437ff4526af5e1443b24c5eacd93b2b49671bc488b5506fae8ac37`. The one binary was copied out of `target/` and used for all of it. That it is this code was seen in what it does: it refuses `all` in a build with no such target (f0d3119d) and holds messages that only the last commit of `dev` added. |
| ODK | `obolibrary/odklite:v1.6.1`, sha256 `655068c3994b…`, the image `odk.sh` runs: ROBOT 1.9.10, GNU Make 4.3 |
| Download | `pr.owl.gz`, 40,041,498 bytes, sha256 `5c6f66fd226f…` on both sides, dated 15 September 2026. It is the file of 19 December. |
| Machine | 4 cores, 15 GB of memory. The builds ran one at a time. |

The ODK side ran as `odk.sh` runs it (its image, its heap, the tree at `/work`), with this
machine's network proxy added:

```sh
docker run --rm --network host -e HTTPS_PROXY=… -e CURL_CA_BUNDLE=/ccr-ca.crt … \
  -e ROBOT_JAVA_ARGS=-Xmx6G -e JAVA_OPTS=-Xmx6G -v "$TREE":/work -w /work \
  obolibrary/odklite:v1.6.1 make all
```

The owlmake side, in a second fresh clone of the same commit:

```sh
om make --plan-only --regenerate
mv Makefile odk.sh ../out/
om make all
```

The lines followed one another in one pair of trees, in the same order on both sides, ODK
first: E, `refresh-imports`, `all`, A, B, C, D. Before each line both trees were stamped with
the time, and a file counts as written when it is newer than the stamp of its own tree.

**What is compared.** `om make --list-targets` prints nine targets, with the Makefile in the
tree and without it: `all`, `clean`, and the seven files `mirror/pr.owl.gz`, `mirror/pr.owl`,
`mirror/pr-mapping-filtered.owl`, `human-pr-mapping.ttl`, `mirror/pr-pre.owl`, `pr_slim.owl`
and `pr_slim.obo`. To these is added every file that either side wrote or removed.

## The lines

**`all`**, the line of the workflow and the readme:

| File | Bytes, ODK and owlmake alike | |
|---|---:|---|
| `mirror/pr.owl.gz` | 40,041,498 | identical |
| `mirror/pr.owl` | 1,005,288,163 | identical |
| `mirror/pr-mapping-filtered.owl` | 495,904,974 | identical |
| `human-pr-mapping.ttl` | 1,426,424 | identical |
| `mirror/pr-pre.owl` | 1,007,161,871 | identical |
| `pr_slim.owl` | 100,725,899 | identical |
| `pr_slim.obo` | 25,986,650 | identical |

**A. Another day and other switches than the plan was written under.** With
`MIR=false IMP=false TODAY=2026-12-18` and `human-pr-mapping.ttl` taken as new, both sides
write `mirror/pr-pre.owl`, `pr_slim.owl` and `pr_slim.obo`, and the two slim files are the ones
the repository committed for its release of 18 December, byte for byte. So the plan holds
neither a date nor one value of a switch.

**B. A curator's edit.** With `PR:000000005` added to `seed.txt` and `all MIR=false`, the
readme's second line, both sides write the five files after the mirror, and all five are
identical. The slim holds the new term (`pr_slim.owl` 100,726,067 bytes).

**C and D.** The bare `make` runs `clean` and downloads `mirror/pr.owl.gz` again, on both sides.
`clean` removes the same three files.

**E. `all MIR=false` before there is a mirror** fails on both sides with exit status 2 and
writes nothing. On 19 December owlmake went on to the second file after the first had failed and
exited with 1.

**F. `refresh-imports`**, which this repository does not have, is refused by both with exit
status 2.

## Which ROBOT is the right one to compare with (issue #179)

The repository names two images: its workflow says `odklite:v1.2.30` (ROBOT 1.8.1) and its
`odk.sh` runs `odklite:v1.6.1` (ROBOT 1.9.10). This compares with the second. Curators release
with it, and it is what the committed files were written with. The plan says so too:
`emulate_odk_version: 1.6.1`.

The other would change this: under v1.2.30 three of the seven files are the same,
`pr_slim.obo` among them, and `pr_slim.owl` differs only in how ROBOT 1.8.1 spells it
(`^^xsd:string` after each string, and nine declarations left out). That was measured on
28 December and is recorded in the issue; it was not measured again. The workflow as it stands
runs out of memory in that image.

## What is different from 19 December

- `om make all` leaves nothing in the tree but the seven files. The folder
  `.owlmake-odk-tmp/`, 1.4 GB on 19 December, is gone.
- The plan no longer states an ontology IRI and a reasoner that the Makefile never names.
- owlmake downloads through the proxy the environment names. It did not on 19 December.
- A build stops at the first target that fails and exits with 2, as make does.

The two defects found on 19 December stay fixed: a target built from a stale file after what it
needs had failed (line E), and `IMP=false` keeping files whose rules never read `IMP` (line A).

## What was not measured

- The image `odklite:v1.2.30`, as said above.
- The steps of the workflow other than `make all`: its checkout and its pull request.

The full report of 19 December, with the way the ODK version was settled, is this file at commit
5caa938a.
