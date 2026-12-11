# pr_slim.owl comes out as ROBOT 1.9.10 writes it, not as the ROBOT 1.8.1 its workflow pins

## What happens

obophenotype/pro_obo_slim at 1998082 names two ODK images: its workflow runs
`obolibrary/odklite:v1.2.30` (ROBOT 1.8.1) and its `odk.sh` defaults to v1.6.1
(ROBOT 1.9.10). `om make all` writes `pr_slim.owl` byte-identical to ROBOT
1.9.10's. Against ROBOT 1.8.1's it differs in two ways: 74,646 lines where
1.8.1 writes a string literal as `"…"^^xsd:string` and owlmake writes `"…"`,
and nine `Declaration(AnnotationProperty(…))` lines owlmake has and 1.8.1 does
not (IAO_0000700, dcterms description/license/title, and oboInOwl
auto-generated-by, date, default-namespace, hasOBOFormatVersion, saved-by).
`pr_slim.obo` is byte-identical to both.

## What should happen

Undecided. The committed `pr_slim.owl` is the ROBOT 1.9.10 form, so the build
as it stands reproduces what the repository commits. If the workflow's image is
taken as the reference, a build from this Makefile would have to write the
1.8.1 form; it was not measured whether stating `emulate_robot_version: 1.8.1`
gives it.

## Who is affected

Only pro_obo_slim, and only if its CI image (v1.2.30) rather than its `odk.sh`
image (v1.6.1) is what a build is compared with.
