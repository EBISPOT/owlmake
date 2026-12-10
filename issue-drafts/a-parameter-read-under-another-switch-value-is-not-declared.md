A parameter read while the rules of another switch value are read is not declared

## Reproduce

```make
PAT = true
ifeq ($(PAT),true)
FILES = a.txt
endif
out.txt: $(FILES)
	echo built > $@
a.txt:
	echo a > $@
```

Under `PAT=false` nothing assigns `FILES`, so `make out.txt PAT=false` reads it
from the environment: `FILES=a.txt make out.txt PAT=false` builds `a.txt` first.

## Expected

`FILES` is a parameter of the build under `PAT=false`, read in a prerequisite
list: declared, `fixed`, and a run that gives it a value is refused by name —
as the same read is when it happens under the configuration's own switch
values (#145).

## Measured

On `claude/issue-151-parameter-branches` (based on `dev` c0cc4e7).
`OdkRepo::configuration_under` resolves the configuration under the other value
of a switch and then replaces that resolution's parameter registry with the
first one's, so what the second resolution registered WHILE ITS RULES WERE READ
(target names and prerequisite lists are expanded then) is dropped; only reads
made afterwards, when recipes are planned, are declared. With the registries
merged instead, the plan files of two of the six reference repositories gain
fixed parameters: CL 6f1366a `DOSDP_TSV_FILES_CLUSTERING`,
`DOSDP_TSV_FILES_DEFAULT`; OBA 0a8b7d8 `DOSDP_OWL_FILES_DEFAULT`,
`DOSDP_TSV_FILES_DEFAULT` (each assigned only inside `ifeq ($(PAT),true)` and
read in a prerequisite list outside it). ECTO, EFO, MONDO, UBERON: no change.

The same holds for a conditional ON a parameter that sits inside a branch only
another switch value selects: its outcomes are not recorded (#151 records them
for the configuration's own switch values only).

Not measured: the small tree above under owlmake; any build.

## Note

#151 merges the registries for the resolutions it adds (one per parameter
case) and leaves the switch resolutions as they were, so that this change is
made, and its effect on the plan files reviewed, on its own.
