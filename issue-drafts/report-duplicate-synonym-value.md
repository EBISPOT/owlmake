`report` under ODK 1.5.1 to 1.5.4: ROBOT leaves the value of `duplicate_exact_synonym` empty, and owlmake writes it

## What happens

The quality report has a row for each exact synonym that two terms share, and the last column says which synonym it is. ROBOT 1.9.6 and 1.9.7 leave that column empty. Because rows that are the same are written once, a term with two shared synonyms then has one row in place of two. owlmake writes the synonym, and a row for each, also in a build that says it follows ODK 1.5.1 to 1.5.4.

ROBOT is wrong here: the reader is told that a synonym is shared and not which one. ROBOT 1.9.5, before it, writes the value.

## What should happen

Without emulation: nothing changes, owlmake's report is right.

In a build that follows ODK 1.5.1 to 1.5.4, the report has the bytes ROBOT 1.9.6 and 1.9.7 write, by an entry in the list of faults (`src/emulation/list.rs`). It belongs beside the four checks that #1255 lists.

## Who is affected

Three repositories on ODK 1.5.4. RBO's report on `rbo.owl` has 114 such rows with the ODK and 127 with owlmake, SLSO's on `slso.owl` has 87 and 92, and that of the developmental stage ontologies on `life-stages-full.owl` has 72 and 75. The rows are warnings, so no build passes or fails for them, and the reports are not part of a release.

Suggested priority: low

## Compared with

ROBOT in the images `obolibrary/odkfull` v1.5 (1.9.5), v1.5.1 (1.9.6) and v1.5.4 (1.9.7), on 31 December, with owlmake at `95d3739c`: the checks and a release of each of the three, and a small file with two terms that share a synonym. Later releases of ROBOT were not run for this.
