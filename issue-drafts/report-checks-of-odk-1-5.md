`report` has the checks of ODK 1.6 in a build that follows ODK 1.5

## What happens

Four checks of `robot report` were others in the ROBOT versions of the ODK 1.5 releases. A build whose `owlmake.yaml` states `emulate_odk_version: 1.5.4` gets the checks as ROBOT 1.9.8 (ODK 1.6) has them, so its report has fewer or other rows than the one the repository's own ROBOT writes.

- `lowercase_definition`, in ROBOT 1.9.5, 1.9.6 and 1.9.7 (ODK 1.5 to 1.5.4): it also tells of obsolete terms. From 1.9.8 on it does not.
- `duplicate_exact_synonym`, in ROBOT 1.9.5 (ODK 1.5) alone: two synonyms count as the same only when upper and lower case agree, and a synonym marked as an abbreviation or an acronym counts too.
- `invalid_xref`, in ROBOT 1.9.5 alone: it accepts a `|` in the part before the colon and refuses a `.` there. From 1.9.6 on it is the other way round.
- `missing_subset_declaration`, in ROBOT 1.9.5 alone: the file of the check is another one, but only its text of explanation and a line break at its end differ, so it finds the same.

An example is an obsolete term with the definition `lower case.`. ROBOT 1.9.5, 1.9.6 and 1.9.7 write this row, and owlmake under the same release writes none:

```
INFO	lowercase_definition	SLSO:0000001	IAO:0000115	lower case.
```

(ROBOT 1.9.5 writes the term as `obo:SLSO_0000001`.)

## What should happen

In a build that states an ODK 1.5 release, `report` runs the checks that release has. Each of the first three becomes an entry of `src/emulation/list.rs`, as a convention, for the releases named above. Without emulation nothing changes.

## Who is affected

The 13 repositories that ODK 1.5 to 1.5.4 generated, where they have such terms. None of the rows is of the level ERROR in the standard profile (`lowercase_definition` is INFO, the other two are WARN), so no build passes or fails for it. Only the text of the report differs.

Suggested priority: low

## What it was compared with

`robot report --fail-on none` in the images `obolibrary/odkfull`, on two small files:

- An obsolete term with a definition in lower case: v1.5 (ROBOT 1.9.5), v1.5.1, v1.5.2 and v1.5.3 (1.9.6), v1.5.4 (1.9.7) and v1.6 (1.9.8). `om report` under each of the ODK 1.5 releases but 1.5.3 was compared with it.
- Two terms with the synonyms `Same` and `same` and the cross-references `a|b:1` and `a.b:1`: v1.5, v1.5.1, v1.5.4 and v1.6.

The checks themselves were read out of `robot.jar` in v1.5, v1.5.4 and v1.6. The three differences between 1.9.5 and 1.9.7 and the one between 1.9.7 and 1.9.8 are all there are.
