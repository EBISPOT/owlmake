## Customize Makefile settings for checks

# The repository's own lists of checks and exports, which the standard rules
# read where they run the queries.
SPARQL_VALIDATION_CHECKS = owldef-self-reference label-with-iri
SPARQL_EXPORTS = basic-report edges

# The release that generated the build file, as a rule of the repository reads it.
reports/odk-version.txt:
	echo $(ODK_VERSION_MAKEFILE) > $@
