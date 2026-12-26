# Unfinished: #688, #689, #697, #698

Delete this folder before a pull request. No test covers this work yet.

## What is changed

- `src/cmd/extract.rs`, `src/cmd/objects.rs`: a subset is reasoned over the imports and
  made of the root's own axioms and the entailed ones (#688). `--imports exclude` only
  decides which object properties count as relations. An individual with an entailed type
  or link is left out (#698).
- `src/reason/el.rs`: `materialize_individuals`; links of a class to itself; a
  restriction stated of two classes or more has a concept of its own, so a union has it
  when each member does (#697). The last applies wherever unions are eliminated.
- `src/ubergraph/edges.rs`: keeps `om ubergraph` as it was, without links of a class to
  itself. The `relation-graph` program does write those.
- `src/io/owlrdf.rs`: a built-in entity gets a section when something is stated of it
  (#689). A datatype only the header names is written as each of ROBOT and OWLTools does.

## Compared

`comparisons.tar.xz` has each input, command (`list`), ROBOT 1.9.10's output (`rb/`), and
OWLTools' (`dt689/owltools/`). `one.sh` runs a line, `cmp.py` compares; `cmp.py` holds a
path that has to be set. Lines with the same bytes as ROBOT:

| folder | before | with this work |
|---|---|---|
| `sub680` (`extract` options) | 122 of 157 | 154 of 157, before #689 was changed; not run since |
| `sub688` (subset: imports, individuals, unions, links to itself) | 34 of the first 104 | 244 of 247; ROBOT crashes on the other 3 |
| `dt689` (`convert`, built-in entities with annotations) | 251 of the first 340 | 344 of 355 |
| `dt689/owltools` | 13 of 27 | 27 of 27 |
| `wh688` (`--reasoner whelk`) | 101 of 102 | 101 of 102 |

`uberon/`: `extract -i uberon-base.owl --method subset --term-file X.txt --term-file
keeprelations.txt` for cumbo, major_organ, efo_slim and uberon_slim: 2 of 4 before, 4 of 4
with this work (`robot.md5`).

The `dt689` figures were measured before the last two changes to `src/reason/el.rs`, which
`convert` does not use.

## Not done

- All of this was measured on a tree based on 327b3905. The merge with d0275b48 is not
  compiled, and dev 9e5f6853 is not merged in.
- No test written, no defect put back, no whole test file run, no release builds compared,
  MONDO's `mondo-rare` subset not compared.
- 11 `dt689` lines declare a built-in datatype as a class.
- `wh688` line 089 differs on dev too.
