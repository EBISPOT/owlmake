# make: a `for … do … done` joined to other commands by `&&` on one recipe line is split into a step at each `;`, so the build stops at `sh: Syntax error` where make runs the loop (v0.4.27)

**What happens.** A Makefile at the repository root, `q/a.sparql` holding `SELECT 1`:

```make
doc.md: q/a.sparql
	echo "# QC" > $@ &&\
	for file in q/*.sparql ; do \
		echo "### " $$(basename $${file}) >> $@ ; \
		cat $${file} >> $@ ; \
	done &&\
	echo "end" >> $@
```

```
$ om make doc.md
[18:37:22] make: running target `doc.md`
sh: 1: Syntax error: end of file unexpected
[18:37:22] make: [FAIL] doc.md: running target `doc.md`: building doc.md: step: for file in q/*.sparql: recipe command failed (exit 2):
  for file in q/*.sparql
Error: 1 target(s) failed: doc.md
```

`doc.md` holds `# QC` and nothing else. The plan records the loop as four steps, each handed to a shell of its own:

```yaml
  - op: print
    message: '# QC'
    dst: doc.md
  - op: shell
    command: for file in q/*.sparql
  - op: shell
    command: do  echo "### " $(basename ${file}) >> doc.md
  - op: shell
    command: cat ${file} >> doc.md
  - op: shell
    command: done
  - op: print
    message: end
    dst: doc.md
    append: true
```

**Reference.** GNU Make 4.3, same tree: `doc.md` holds

```
# QC
###  a.sparql
SELECT 1
end
```

**Expected.** A loop is one command of the `&&` chain: the steps on either side of it may be read on their own, and the loop reaches its step whole, as a line that is nothing but a loop already does.

**Where it is met.** MONDO's `../../docs/editors-guide/quality-control-tests.md` (mondo.Makefile:89-113 at 73df374) is this shape, twice in one recipe: its plan holds `for file in ../sparql/qc/mondo/*.sparql`, `do echo "### " $(basename ${file}) >> …`, `cat ${file} >> …` and `done` as separate shell steps.

**Measured / read.** The run, the plan and the make output above are measured: owlmake built from dev at 8876b35, GNU Make 4.3. MONDO's plan is measured (resolved plan of `src/ontology` at 73df374, not built). Read in the code, not measured: `robot::parse_command` splits a line at `&&` and `;` before it looks for a control construct, and only a line that is a construct as a whole is kept in one piece. Unchanged by the fix for #132, which touches neither.
