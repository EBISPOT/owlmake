# A recipe that reads a missing file is given a file of the same name from another folder

Suggested priority: medium

## What happens

When a ROBOT command in a recipe names a file that is not there, such as `released/tiny.ofn`, owlmake looks for a file called `tiny.ofn` in the folder the build runs in and reads that one. The run succeeds, says nothing, and the output is made from the wrong file.

It is the same with the Makefile in the tree and from the plan alone.

## What should happen

The recipe fails and names the missing file, as ROBOT does.

## Who is affected

Any recipe that reads two files of one name in different folders, for example the last release beside the current build. Where the other folder's file is missing, the check reads the current file in its place and passes. Not yet seen in a repository; found while testing #700.

## How to reproduce

Compared with GNU Make 4.3 and ROBOT 1.9.11, on dev at 28f8849.

`Makefile`:

```make
q.csv: tiny.ofn
	robot query -i released/tiny.ofn --query q.rq $@
out.ofn: tiny.ofn
	robot merge -i $< -i other/tiny.ofn -o $@
```

`tiny.ofn`:

```
Ontology(<http://x.org/tiny.owl>
Declaration(Class(<http://x.org/A>))
)
```

`q.rq`:

```
SELECT ?s WHERE { ?s a <http://www.w3.org/2002/07/owl#Class> }
```

There is no folder `released` or `other`. `make q.csv` and `make out.ofn` stop with exit status 2 and write nothing. `om make q.csv` and `om make out.ofn` exit 0 and write a file made from `tiny.ofn`. (`robot diff` in the same place does fail.)

## Where to look

`resolve_repo_file` in `src/build/mod.rs` falls back to the last part of the path in the build's folder. `resolve_input` in the same file falls back to it in the output folder, which a release artefact built there needs.
