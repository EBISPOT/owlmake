# owlmake — the rule everything else follows from

## The purpose

**owlmake exists so that an ontology repository can delete its `Makefile` and its
ODK files and still build.** Not "build with fewer dependencies", not "build
faster" — build *at all*, from `owlmake.yaml` alone.

Any work here is unfinished while a repo still needs those files. That is the
acceptance test, and it is not met by a green test suite: delete the `Makefile`
and the `<id>-odk.yaml`, run the build, run the QC, run the repo's own targets,
and see them work.

It is a drop-in replacement. A repository's workflows are not rewritten for it:
each line that ran `make` runs `om make` with every target and every
`NAME=value` it had. A line owlmake refuses where make ran is a defect in
owlmake, and a measurement is taken with the lines as the workflows have them.

One difference is deliberate, so it is not a defect to fix: a download that
fails, one that gets an HTTP error included, fails its target and leaves no
file. `curl` without `-f` saves the error page and succeeds, `wget -O` leaves an
empty file, and a pipeline hides the failure of the download that feeds it;
owlmake does none of these (`build::held_fetch`). `|| true` and a fallback after
`||` still do what the recipe says.

Parity can't mean "shell out to ROBOT/dicer/dosdp-tools" — none of them will be there. It means owlmake's own commands must do everything ODK's recipes ask ROBOT to do.

## The rule

**Every piece of information the build uses must flow through the plan. A single
case where it does not is a critical bug.**

The plan (`owlmake.yaml`) is the whole contract. Ingest — `src/odk/` — is the
only thing that may read a `Makefile`, an ODK yaml, or anything else about how a
repo used to be built. It resolves what it finds and writes the *consequence*
into the plan. Everything downstream reads the plan and nothing else.

This is not a style preference. A build that consults a Makefile "just for this
one thing" works perfectly until the Makefile is deleted, and then fails — or
worse, silently does less. Both have happened here:

- the executor read `$(SRC)`, `$(ROBOT)` and `rule_for(…)` at build time, so a
  plan-only repo lost its edit file and its dependency graph;
- target dispatch asked the filesystem whether an ODK yaml existed, so which QC
  ran depended on a file the plan never mentioned;
- a bare build stopped at the release artefacts because the repo's default goal
  — `all: … release qc` — lived only in the Makefile, and the QC quietly stopped
  running under a workflow still called `ontology_qc`.
- ingest evaluated the Makefile's `ifeq ($(MIR),true)` under the flags of the run
  that happened to generate the plan, so the plan described one flag combination
  and no other. Building with a different one made owlmake declare the plan stale
  and ask for a regeneration — an instruction a plan-only repo cannot follow,
  because the build configuration it would regenerate from is exactly what was
  deleted. `TODAY` went the same way: unknown to owlmake, it substituted at
  ingest and froze one release date into the plan in 93 places.

Each looked like a small exception. Each broke the purpose.

### What this means in practice

- **Ingest resolves, the plan records, execution obeys.** If execution needs to
  know something, ask what plan field carries it. If none does, add one — do not
  reach for the repo.
- **The executor cannot reach a Makefile by construction.** `crate::build::Repo`
  holds directories and a `&Plan`. Keep it that way; if you find yourself
  wanting `OdkRepo` there, the answer is a new plan field.
- **A decision made by reading the repo belongs at plan time**, written down as
  its result — `variables`, `default_targets`, `native_qc`, `requires` are all
  this shape.
- **Nothing in a plan should be inert.** A step that never runs makes the plan
  claim work it does not do; drop it at ingest instead. A recipe line that does
  nothing, or only prints (`true`, `pwd`), is no such step: it runs, and a dry
  run says it.
- **If a target cannot be named from the plan, it cannot be run.** Record every
  rule, including the grouping ones that have prerequisites and no recipe.

### The decision procedure

The rule says information must flow through the plan. These six say *which*
reads are violations.

**P1 — Naming.** The plan names every path the build reads or writes. Execution
may read the **contents** of a path the plan names; it may never **discover** a
path, or a set of paths.

Where a build is given every file of a folder — the pattern tables, a directory
of queries — the file states the **pattern** and what is made from each file it
names (`each:` … `as:`), and the files are read when the plan is resolved: each
time a build starts, and nowhere else but where a recipe lists files as it runs.
That is the plan naming its paths. The executor still holds a plan with every
path in it, and nothing but a stated pattern is read that way.

**P2 — Graph vs data.** Anything that decides **which steps exist** is resolved
at ingest and recorded. Anything that is merely **data a step consumes** is read
at run time from a plan-named path. A useful sharpening: *if a curator can change
it as part of ordinary curation, it is data.* Adding an `owl:imports` and its
`catalog-v001.xml` line is curation — so the plan names the catalog file and
execution reads it, rather than freezing the resolved map. Adding a file to a
folder the build takes every file of — a DOSDP table and its pattern, a query, a
template — is curation too: the file states the folder's pattern, so the new
file is in the next build with no plan rewritten. What is not curation is
changing what is built from those files: another rule, another step, another
folder. That is a change to what the build does, and it is meant to show up as
a plan diff in review.

**P3 — Run inputs.** A caller's choice for *this run* — which targets, which
groups to rebuild, which release date, whether to re-fetch mirrors — is not plan
content. But the plan must **declare the parameter space**, so a repo with no
Makefile still knows the switches exist and what they cover; and a run input must
be passed to the steps that need it, never published to the process environment.

The plan must therefore describe the build under **every** value of a run input,
not the one ingest happened to see. Where a Makefile branches on a flag —
`ifeq ($(MIR),true)` — ingest resolves **both** branches and records each as
declared parameter space; freezing the branch it parsed writes a caller's choice
into the contract. The test is the acceptance test applied to flags: plan a repo,
move the Makefile and ODK yaml out of the tree, then build with a **different**
flag combination from the one that planned it, and get what ODK gives for those
flags.

So **regenerating the plan is never the answer to changing a flag.** If owlmake
ever answers "this plan is stale, regenerate it" to a caller who only changed a
run input, that is this bug: the repo it would regenerate from is precisely what
the plan exists to replace. A staleness check must compare the plan against the
build configuration under a fixed configuration, never under the caller's.

A date is a run input. The plan may carry a default version, but the version must
be read at run time from one field — never pre-expanded into every version IRI,
which fixes one release forever. `$(VERSION)` is the version a run stamps and
`$(TODAY)` the day it runs, two references: `VERSION=` gives the first, `TODAY=`
the second, and the second is the first too only where the version is the day.

A variable the build configuration reads and leaves to its caller is a run input
too: one it never assigns, or assigns only as a default (`NAME ?= VALUE`). Make
takes its value from the command line or the environment, so the plan declares it
(`parameters`), each step that reads it refers to it (`{param:NAME}`), and the
value is taken when the build runs — command line, else environment, else the
default. Ingest is never handed a caller's assignment or environment, so
`--regenerate WHO=bob` and `--regenerate` write the same bytes. Where the plan's
*shape* depends on such a variable — a target's name, a
conditional, a path no rule needs — the plan is written under the default and says so
(`fixed`), and a run that gives another value is refused by name.

A file a rule needs may be a run's to name: `$(DIR)/a.txt` with `DIR ?= data`, or
`$(X).tsv`. The plan states the target twice, for a run that names no value with the file
the default gives (`data/a.txt`), and for one that does with the reference
(`{param:DIR}/a.txt`), and the run then looks for the file it names among the targets and
the pattern targets as for any other. So it is in a name with a `%`, and a function that
makes the same of the name for every value is stated by what it makes: `$(notdir $<)` is
`a.txt`. One that does not (`$(notdir $(X).tsv)`) holds the variable to its default. Each such
name is one word, so a value that is none (`DIR='a b'`) is refused by name for the targets that
need the file, and is nothing to the others. A variable the configuration goes on to assign
below the rule is held to its default. The default may be made of another variable
(`DIR ?= $(BASE)`), which a run may name as well.

A target may be a run's to name where every run names it: `$(X).out` with
`X ?= $(error set X)`, or with `X` unset under a line that stops the build of a run that leaves
it so. The plan then states the target by the reference (`{param:X}.out`), and a run puts its
value in place wherever the plan names the target, before it looks for what it is to build. A
run that gives a value that is no part of one name is refused by name, and so is one that gives
the target the name of another. No such plan is written where the name decides more: a pattern
(`$(X)/%.out`), a folder a recipe takes off it (`$(@D)` of `$(X).out`), a line for a pattern
that gives a variable. A variable with any other default is held to that, as above.

A file goes by its name without the `./` it opens with, whoever writes it: for `DIR=./other`
the target needs `other/a.txt`, and for `DIR=.` it needs `a.txt`. A recipe that has the name
from the build (`$<`, `$^`, `$(dir $<)`) has it so, which the plan says by a reference of its
own, `{param:path DIR}/a.txt`; one that writes `$(DIR)/a.txt` itself has the value as it was
given. Two rules for one pattern may then need the same files, `%.out: $(DIR)/%.txt` and
`%.out: %.txt` for `DIR=.`. They are one rule in such a run, the later, unless the recipe of
the first makes other files with it. A function that looks for the value in such a name,
`$(patsubst $(DIR)/%,%,$<)`, finds it for `DIR=other` and not for `DIR=./other`. The target
then says how a run may not write the value (`not_written_as: {DIR: ["./"]}`), and one that
does is refused by its name.

Two names that a target needs may be one file: `$(X).txt` and `b.txt` in a run with `X=b`, and
`%.txt` and `b.txt` where `b.out` is made. A recipe reads each file it needs once (`$^`, `$?`,
`$|`), so the plan states the steps for files that are all told apart and, beside them, what is
done where some of the names are one file (`if_one_file`). A run in which names are one file in a
way the plan does not state is refused where it would make the target. A recipe that writes the
names itself does the same either way, and its target says nothing of it.

A folder outside the repository is no part of that shape. Where a path opens with a
variable that a run may name, and the default of the variable is an absolute path or
nothing (`$(ODK_RESOURCES_DIR)/obo.epm.json`), no rule of the build makes the file, so the
plan states the path with the reference (`{param:ODK_RESOURCES_DIR}/obo.epm.json`): among
the prerequisites of a target, and where a step names it. The run puts the folder in place,
and the file is looked for there. A mirror made from such a file is stated so as well. A
pattern over file names that reads the variable is written under the default.

A default may be made of something else: another variable (`NAME ?= $(OTHER)`),
what a command prints, the files a pattern names, the target. A command between backticks
(``DAY ?= `date +%F` ``) is one the shell of a line runs, and an ontology command is given what it
prints as the line runs. Or it may be one
value here and another there, as another variable's value or the line it is read
on decides. The plan then says so (`computed`), the steps hold what makes it, and
each target that reads it says how it is built in a run that names a value.

One list is a run's to fill. Where all the prerequisites of a target are one
variable that the configuration assigns no text to, or never assigns — ODK's
`TSV =` and `validate-tsv: $(TSV)`, documented as `make TSV=my.tsv validate-tsv`
— or gives the name of one file — HPO's `MERGE_TEMPLATE_FILE = NOFILE` and
`merge_template: $(MERGE_TEMPLATE_FILE)` —
the plan states them as the names a run gives (`each: '{param:TSV}'`), and that one
name as what they are in a run that gives none. They are
read when the plan is resolved, as a pattern's names are, and a pattern among them
(`TSV=data/*.tsv`) is the files there are of it then; `$<` and `$^` in the recipe
are the first of them and all of them. A `filter-out` of texts around the variable
(`$(filter-out b.txt,$(TSV))`) leaves words out of what the run gives (`except`), and a `filter`
takes none but those like its texts (`matching`). A recipe may count the names (`$(words $^)`), take
the first or the last of them, and have each as often as the run gives it (`$+`, `repeated`). The
environment gives them only to a variable that is never assigned, as for any parameter. It is
so only where the plan can state what the recipe makes of the names, as it does for a pattern's.
Elsewhere a run that gives several names is refused by name, and the plan is written
with the list as the configuration has it: beside another prerequisite, for a
variable a conditional tests or decides, and for one given a default (`?=`). There a run
may give one name. One assigned below the rule takes none.
A variable the configuration assigns the name of one file may stand beside other
prerequisites too, where the recipe does not ask for all of them (`$^`), and an ontology
command may name the file by the variable: MONDO's `merge_template: $(MERGE_TEMPLATE)`, with
`--template $(MERGE_TEMPLATE)`. A run then gives one name and no more, and the plan says so
(`one_file`).

A command line belongs to the repository: its workflows keep the lines they
have, with `om make` where `make` stood, so every `NAME=value` on one is taken
as make takes it. A variable the build configuration assigns and the build
reads is one the plan is written under, unless only recipes read it (below).
The plan states it with its value (`assigned`), and a run that names it gives
that value, which changes nothing, or is refused by name — the same with the
build configuration in the tree and without it. The ontology command (`ROBOT`)
may also be named another way that is the same command to every step: another
path to the same program, other logging, the plan's own catalog. A step whose
text spells it as the plan wrote it is refused, by name, where it would run.
Any other name is one the build never reads: it reaches no step's text, and it
is in the environment of every process a step starts, which is where make puts
it. The plan is what tells the two apart, so an assignment that should have
changed the build is never accepted and ignored. `tests/plan_time.rs` holds
every fixture to this against GNU Make: planned under one caller's values,
built from the plan alone under another's.

Text of a recipe may read as a reference of the plan's: `$${version}` is a variable of the
recipe's shell, and `jq '{version}'` a program. The plan states it with a `!` after the brace
(`${!version}`), which is no reference, and the run leaves the `!` out (`plan::text`). What a run
gives a parameter is text as well, whatever it reads as.

A command line gives a value by every operator make reads there: `NAME:=value`, `NAME+=value`,
which adds to what stands before it on the line or in the environment, and `NAME?=value`,
which leaves both as they are. A name is whatever make reads as one (`a,b`, `.a`, `1`). What is
refused says why: a value a command prints (`NAME!=command`), one that refers to another
variable (`NAME=$(OTHER)`), and a name no plan holds: one with a quote, or one of make's own
(`.RECIPEPREFIX`).

A variable only recipes read is carried instead, where the plan can hand a
run's value to it. The build configuration assigns it plain text and nothing
but a recipe reads it, and either its value would decide the test of a recipe's
`if` while the plan is written — MONDO's `if [ $(GITHUB_ACTION) = false ]` — or
every reading of it is text a shell runs, a step a shell runs as owlmake's
own step would (`rm -f $(CLEANFILES)`, `wget $(URL) -O $@`), or the one word of an option that says how
an ontology command does its work (`report --fail-on $(REPORT_FAIL_ON)`, `convert --format $(FMT)`): a
level, a format, a reasoner, a limit, and no file, nor a word that is part of a file's name as well
(`query --queries q.rq --format $(FMT)`). Ingest then writes no value into a
step: the branch stays in the plan, and the variable is a parameter whose
default is the assigned value and that only a command line gives another
(`command_line_only`), since make lets no environment replace an assignment.
Every other reading of it follows a parameter's rules. Unless a recipe tests
it, a variable read anywhere else in an ontology command, whose options owlmake
reads itself; as the program a step runs; by a copy, a move or a sort, which
owlmake does its own way; or under a function, stays a variable the plan is
written under, and so does any variable that a rule's name, a prerequisite, a
conditional or an immediate assignment takes the value of, or that a line calls
(`$(call NAME,…)`). A function that puts the value into its answer as it is
(`$(addprefix $(NAME)-,a b)`, and `addsuffix`, `subst` and `patsubst` by what they put in) is
none of those: a recipe then has the value in each word. `patsubst` reads a `%` of what it
puts in, so a value with one there is refused by name (`no_pattern`). So does a recipe that reads
the words of a value and nothing between them, `$(strip $(NAME))`, which the plan refers to as
`{param:strip NAME}`.

Its value may be made of other variables: ODK's
`CLEANFILES = $(MAIN_FILES) $(SRCMERGED)` and `GHVERSION = v$(VERSION)`. The default
then refers to those of them a run gives a value (`default: 'v{version}'`,
`default: '{param:KEPT} b.txt'`), so a run that names one of them changes it, and holds
the text of the others. One whose value holds what a command prints, the names of files,
the target or a switch stays a variable the plan is written under. One that is
what a command prints as the build starts, and nothing else (`TAG := $(shell git describe)`), a
command line may give: every step that reads it refers to that capture, and the plan says so of
the capture (`given_by_command_line`). The command runs in such a run too.

A recipe may add to a variable that is the run's to give, or that has a default in plain
text: `$(eval NAME += more)`. That adds to what the environment gives it, and to the default
where that gives none, and a value from the command line stands as it is, so each target that
reads it says how it is built then (`replaced_by_command_line`). With `$(eval override NAME +=
more)` it is added to as well.

A line may give a target a default (`x.txt: V ?= own`). It counts only where the variable
has no value where the line stands, from the run's environment or a line above. Where what
the environment gives would reach a recipe otherwise than a plan states, the parameter says
what depends on it (`held_in_environment`): the `value`, which one on the command line
settles, or which `processes` have the variable, which none does. A run whose environment
gives the variable is refused by name.

A value a make has on its command line is the target's own where a line gives the target
the variable, so a default that keeps the variable from every target (`x.txt: private V ?= 1`)
keeps it from none of those. What a line for a pattern adds to such a value (`%.txt: V += a`)
no plan says, and the target is refused by name.

A variable the configuration marks `export` is in the environment of every
process a step starts, as the run's assignments are, and names the proxy a
download goes through. The plan states each with its value (`exported`): one made
of other variables refers to them as a step does, and one made of what a command
prints has the command run when a target's recipe is about to, once for each
target. A run that assigns the variable gives its own value.

A command whose output the build takes, a `$(shell …)` or a `!=`, is no step's. It
runs in the environment that the make in the image of the ODK a build follows gives it. In a
build that follows ODK 1.7 (GNU Make 4.4.1) that is the environment of the recipe it stands in:
what is exported and what the command line assigns. One that runs as the build starts has what
the lines above its own export, and the plan says of the command which variables are otherwise in
its environment than in a recipe's (`environment`). In any other build (GNU Make 4.3) it is the
environment the run was started with: nothing the command line assigns and nothing exported is
in it.

A value made of the target being built (`export AT = $@`), which may be a default too
(`export AT ?= $@`), and one a line gives a single target (`x.txt: NAME = own`), is stated
by that target, as a step that leads its recipe (`op: export`). The make of ODK 1.7 takes a
target's lines about its exports another way, and a build that follows it does: what one line
says of the environment stands until another says otherwise (`x.txt: export V = 1`, then
`x.txt: V = 2`), and one may say `unexport`. A variable the configuration marks `unexport` is stated
as `false`: no step's process has it, whatever a run gives it. One that it assigns
and does not export has its value in a step's environment only where the run's
environment has the variable, as make has it; the plan states that (`replaces`) for
the variables a recipe has its shell read (`$$NAME`), and for the ones shells and
other programs read by themselves (`PATH`, `HOME`, `TZ`, a proxy). A script that
reads any other one from its environment is given the run's.

The shell the configuration names (`SHELL`, `.SHELLFLAGS`) is stated once for the
build (`shell: [bash, -eu, -o, pipefail, -c]`), and every recipe line, branch test and
captured command runs in it. Under `-e` a line that goes on behind a `;` is one step
that shell runs whole, since what follows a command that fails is the shell's to say.
What a plan cannot state is refused by name: a shell for one target alone, one known
only when the build runs, `.ONESHELL`, a program that is no shell.

The shell may be a script of the repository's: the Gene Ontology's `SHELL=./stamp.sh` times
each line. What a script does with a line is its own to say, so the plan names it
(`shell: [./stamp.sh, -c]`) and states every line of a recipe whole, an ontology command too,
and owlmake carries out no part of one itself: the script is given each, and the `robot` a line
starts is owlmake's. Every reading of a variable in a recipe is then text a shell runs, so one
that only recipes read is a run's to give wherever it stands (`ROBOT_ENV='ROBOT_JAVA_ARGS=…'`).
A target is stated one way, by the shell the plan is written with. A run that has a script for
its shell where the plan has steps of owlmake's own is refused by name: `ODK_DEBUG=yes`, which
has every line run by `run-command.sh`, and `SHELL=./stamp.sh` on a command line.

A target whose recipe does not finish is left as make leaves it. A run that is
interrupted takes the file it was making with it, in every build. A recipe that fails
does where the configuration has `.DELETE_ON_ERROR`, which the plan states
(`delete_on_error`). Neither touches a file the recipe had not changed, or one of a
target the plan lists as `precious`: the names and patterns of `.PRECIOUS`.

A file a rule makes only on the way to others is removed once the build is done, unless a
line keeps it: `.PRECIOUS`, `.SECONDARY`, or its name among a rule's targets or
prerequisites. The plan states the ones removed (`transient_targets`). Where such a line
stands inside a conditional on a switch, it states too what a run under the other value
keeps or removes (`transient_target_cases`), and which targets are `precious` to it. Two lines
that keep one file, each under a switch of its own, have it go where a run turns both off, and
that is a case of the two. A missing one is made after everything else its
target needs, and only where the target is made. Where `.INTERMEDIATE` names what is made from
the files of a pattern, the plan states it as the pattern, under a key of its own
(`listed_on_the_way`), and says which of these a run has under its own
values of the switches where the line stands inside a conditional. A file of those that a rule
names stays in a run without the line, and one that is precious stays in every run.

A file on the way that is there already is a file like any other where patterns alone name it: it
is made again where it is older than what it is made from, and stays. So is one that a line names
(`.SECONDARY`, `.INTERMEDIATE`) where it is there as the run comes to it for a target that needs
it. Where the run comes to it behind another file on the way that is not there, it is on the way
all the same: it is made again only with what needs it, once all else that is needed is made, and
goes when the build is done, though it was there before the run. In a build that follows ODK 1.7
one of those that the run did not make stays. The plan tells the two apart by the
name or the pattern it states among the files it removes and the `precious` ones: with
`.SECONDARY: f.b` and `.PRECIOUS: %.b` it lists both `f.b` and the pattern. A line that names no
file (`.SECONDARY:`) has no pattern among those it removes, and says nothing of a file that
patterns alone name but that it stays.

A target with no recipe that what it needs writes (`all.txt: write`) is as old to the rest of the
run as it was when its turn came, so what is made from it is made again by the next run.

One run of a recipe may make several targets: those of `a.txt b.txt &: c.txt`, and those of a
pattern rule with two (`%.g %.h: %.a`). Each is out of date by its own file, and in the first
kind by what any of them needs. The recipe runs for the first that is, and the others are then
made, whether or not it wrote them: it runs once however many jobs there are, under `-B` too,
and for the one that a single job comes to first.
The plan states the steps once (`made_by`), or for each where they name it (`made_with`).

What a target needs is made in the order its lines name it, an order-only prerequisite among
the others: with `a: b | c` and `a: d`, `c` is made before `d`. The plan lists it so in `needs`,
and says in `order_only` which of it is.

With several jobs, a release starts what needs no import module beside the modules, so a module
that fails ends the run after what was started with it. No rule says which modules a file has
that an ontology command makes from the edit file, which imports them: it is made of those there
are when its turn comes in the sequence, however many jobs there are.

The standard build's switches (`IMP`, `MIR`, `PAT`, `COMP`, `IMP_LARGE`) are
switches only where a conditional tests them. One that only recipes test is a
variable like any other, so MONDO's `if [ $(IMP) = true ]` is a branch of the
plan. The recipes of what owlmake builds with an engine of its own — a mirror, an
import module, the pattern products — are read with their switches on, and the
plan says under `gating_flags` which they test: whether the engine runs is what a
run says of the switch. Any other variable the test of such a recipe reads
(`if [ $(IMP_LARGE) = true ]`) is a branch of the steps of the mirror or the module, and a
run that turns every step away leaves the file as it was, there or not. What else such a
recipe reads is the run's to say as in any other recipe: a command (`$(shell echo $* | tr a-z A-Z)`)
runs when the recipe is about to run, once for the mirror at hand, and the steps of the mirror
hold it as a `capture`; a variable the configuration leaves to its caller is a parameter. Where a
case of one gives a mirror another recipe, the import states the mirror whole for that case
(`mirror_branches`, with `given`), and where a switch gives it one too, the parameter is held to
its default. In a build that makes any of those, one the configuration
gives only a default (`IMP ?= true`), or tests and never assigns, takes its value
from the environment of a run as well, and is off where nothing gives it one; the
plan states it under `parameters` too (`switch: true`). In any other build it is a
variable like any the configuration leaves to its caller.

A variable the configuration gives only a default, or never assigns, is a switch like
that in any build where every conditional on it stands inside the block of another
switch and compares it with a boolean word: `ifeq ($(DEEP),true)` inside
`ifeq ($(FAST),true)`, with `DEEP ?= false`. Its default stands above those
conditionals, in the same half of a block, and a build that no plan can state with it
as a switch holds it to its default.

A target may have several rules, each run for what it needs itself (`x:: a` and `x:: b`). The
plan states them in order (`op: rule`), and what the recipe of one assigns (`$(eval V := 1)`)
is there for those after it in a run that runs that one (`gives`). One with no recipe takes that
of the pattern target that makes the name for the files there are (`by_pattern`). It is refused
by name where that recipe names all the rule needs (`$^`), or a line gives the target a variable
of its own.

Under `-k` the rules of a target after one that fails are run all the same. Where the first of
them went well, one target fails with it, the first that comes to it in the order one job goes,
and every other is made from it as its rules left it. The run has failed.

A rule for any name at all (`%: %.sh`) makes a name that is asked for, or that a rule of its own
names, and none that a pattern rule needs, and no pattern rule is used twice on the way to a
name. Nor does it make one whose name says what kind of file it is: one that fits another
pattern, or ends in a suffix make knows. The plan states the ones it knows by neither a rule nor
a file (`not_for`).

A name with a `%` that no pattern has is that of a file: `%.log` of `out.txt %.log: a.txt`,
where the first name has none, and `a\%.log`, which is `a%.log`. The plan states the target by
that name.

A run may give any switch either value, and several of them at once. Ingest reads
the configuration under the other value of each switch, and under those of two or
more together where they have a part in one thing: two variables of one
prerequisite list, a conditional inside another. A branch, a goal and a case of
what is exported name the switches they are for (`group`, or `groups` for several),
and a run is built by the one that names the most of its own. A switch may make another
thing of a target for one case of a parameter, or for the values a recipe gives: VBO's rule
for a module stands under `IMP`, and `ifeq ($(WIKIDATA_REFRESH),true)` gives it a second. A
branch or a goal then names both (`given` or `assigned`, with `under: {IMP: 'false'}`), and
under its switches a run of that case is built by those branches alone. Where a switch and a
parameter decide anything else together — the value of a variable, what is exported, whether a
file made on the way to others is kept — the parameter is held to its default. What the variables of
the configuration are under those values is stated as well (`switch_variables`), so
a run is held to the value a variable has in the half it builds: with `X = false`
and `extra.txt: $(EXTRA)` inside `ifeq ($(X),true)`, `X=true EXTRA=a.txt` is
refused by the name of `EXTRA`. That holds for another switch too: with
`PAT = $(IMP)`, a run given `IMP=false` has `PAT` off, and one given
`IMP=false PAT=true` has it on, so ingest reads the configuration under the two as
well. A switch nothing depends on, `IMP` in a repository
that imports nothing, is no switch of the plan, and a run may name it with any
value.

What a conditional on a parameter makes of the variables is stated in the same way
(`assigned_cases`), and so is what the values a recipe gives make of them. With `V = 1` inside
`ifeq ($(X),a)` and `V = 2` in its `else`, `X=a V=1` names the value `V` has there and builds,
and `X=a V=2` is refused by the name of `V`, though `V` is `2` in a run that names nothing. A
variable that one half assigns and the other leaves to the run, or gives a default, takes a
value of the run's environment in the runs of the other half alone. Where a rule or a conditional
reads it, such a run is held to the default, and where conditionals alone do, to any value that
they do not tell from the default (`told_by`). In a run of the half that assigns the variable
nothing is read of what the environment holds for it, and where no value of it is stated for those
runs the plan says so (`environment_ignored`): a runner's environment holds many variables, and
one of them is no reason to refuse a line.

Where a variable has its value from is the run's to say (`$(origin NAME)`), and so are the targets
it is asked for (`$(MAKECMDGOALS)`). The plan refers to each as a parameter that no run names and
that every run gives a value by what it is (`plan::asked`). `origin NAME` is `command line` or
`environment`, and in a run that gives `NAME` no value its default, which is what the
configuration makes of it: `file`, or `undefined`. `origin NAME =` is that of a variable the
configuration assigns, which the environment has no part in. What a build looks for among the
targets is one too, `goals clean` for `$(filter clean,$(MAKECMDGOALS))`, so that a run is told by
whether it asks for that target and not by all it asks for. A conditional on one of these is
declared parameter space, as it is for any other parameter: GO's `$(error …)` in a run that asks
for `github-release` and gives `RELEASEDATE` no value is a case of the two (`stops`).

A switch turned off takes away the rules that stand under it and no others. With
`IMP=false` a module or a file cut from a mirror whose rule stands outside the switch
is made by that rule, and one whose recipe tests it (`if [ $(IMP) = true ]`) has that
recipe run. `--keep imports` names the group, and keeps every module. `MIR=false` and
`--keep mirrors` go by the same rule for a mirror: its import says that the rule stands
outside the switch (`mirror_outside_its_switch`), as those of OBA's `swisslipids` and
`lipidmaps` do.

What needs a name that a switch took the only rule of fails, as it does where nothing ever made
the name, whether the name is of a file or of none (`mirror-a:` and `.PHONY: mirror-a` inside
`ifeq ($(MIR),true)`, and `mirror/a.owl: mirror-a` outside it). A name is phony in the runs that
have a line which says so, and where that line stands under a switch and the rule of the name does
not, the target says it (`phony: true`). One that is phony and has no rule is a target with nothing
to do, and the plan states it as that; one that is not, it states as a target with no rule.

Another rule may make a mirror where a switch has its other value: a pattern rule outside
`ifeq ($(MIR),true)` beside a rule of the mirror's own inside it, the rule in the half of an
`else`, or the rest of a recipe that tests the switch. The import states each such case whole
(`mirror_branches`), and a run is held to the one that names the most of its switches, as it
is for a target. A recipe that then only prints a line (`@echo "Not refreshing $@"`) makes no
mirror: the run prints it, and makes what is made without one. The plan states it as a case where
the rule is the mirror's own, and as the pattern target it is where it is for any mirror.

A mirror is made as any file is. One that is there is left where only pattern rules make it
and what they make it from cannot be had (`mirror_by_pattern`), and where a rule of its own
does and nothing it is made from is newer (`mirror_by_its_age`), whatever its recipe does.

A value selects the half make takes for it, which is told by the text it is compared
with and not by what it sounds like: `QUICK=yes` is off under `ifeq ($(QUICK),true)`,
and `KEEP=no` is on under `ifneq ($(KEEP),false)`. The plan states the texts under
`switch_words` where they are not `true` alone. A value the configuration tells from
both of the ones the plan is stated under is refused by name, and so is one whose own
text a step would hold in place of the stated one's.

A variable the configuration also reads where it does not assign it is both:
MONDO's `OTHER_SRC` stands in a prerequisite list above its assignment, and
uPheno assigns `DOSDP_OWL_FILES_DEFAULT` only where `PAT` is on. There it is a
parameter, unset unless the environment gives it a value; elsewhere it has the
assigned value. The plan states it under `parameters`
and under `assigned`. A command line replaces it in both places, and each target
that reads it says how it is built then (`replaced_by_command_line`), as one that a
line gives a value of its own does (`x: NAME = own`, `%.txt: NAME = own`). So the
environment and a command line build two things of `ifeq ($(MODE),fast)` above
`MODE = plain`: each has the half for `fast`, and only the second gives `fast` to a
recipe that reads `$(MODE)`. Where the plan's shape depends on it, a command line
gives the one value both have or is refused by name.

`NAME += VALUE` where nothing has assigned `NAME` adds to what the environment gives
it, so such a variable is both as well.

The release version and the day decide which rules exist as such a variable does, and the
plan is written under the ones the configuration gives. Where a conditional compares either
alone with a text, a run may give any value that the text tells as it tells the
configuration's: under `ifdef VERSION` that is every one but an empty one. So it may where
the conditional compares a text made of one: `v$(VERSION)` is `v4` for the version `4` alone,
is `release` for none, and is itself for every one. The plan states the texts under
`switch_words` as it does a switch's, and `defined` where the version is made of something
else (`VERSION = $(TODAY)`), since what `ifdef` asks for is the text. Where a conditional
compares a parameter with a text made of either (`ifeq ($(MODE),v$(VERSION))`), it is the
parameter that is told apart, by that text for the version of the run (`cases: ['v{version}']`).
One with text beside it (`ifeq (x$(MODE),xfast)`) is told by what the other text has in its
place. Several that a conditional compares together (`ifeq ($(A)$(B),11)`) are each told by the
part of the text that may be theirs, where there are few enough ways to part it. Else one of
them is held to its default.

A value is the whole text, the blank it ends with included: `X=a ` is another value than `a`. The
version and the day may be given with a blank in them, which a line a shell reads has as it is,
and a target that takes either as one word, a file's name for one, fails and says so. So does one
that takes as text a version or a day which holds a command between backticks. Where a
line reads a variable between two that assign it (`V = 0`, `W := $(V)`, `V = 2`), the plan is
written under both values, and a run that names it is refused by name, though it gives the last.

A line of the configuration may stop a build itself: `$(error …)` inside `ifndef WHO`, or
`$(if $(WHO),,$(error WHO is unset))`. Which runs it stops is a case of the parameters it
asks about. The plan is then the build of a run it does not stop, and `stops` states each
case it does stop with the text it says, and the values of the switches it stops it under
(`under`) where it is some alone, or the values of the switches alone where no parameter
decides it. The configuration is read on past such a line, so what the runs it does not stop
build is told as for any other. A default may stop a build too (`WHO ?= $(error set WHO)`):
each target that reads it stops, in a run that names no value, and where a rule needs a file
by it every target does. A build that one stops for every value of its parameters and its
switches is refused when the plan is written.

One the configuration marks `override` has the assigned value whatever a run gives it,
below the line that does; a run may name it with any value, and no process a step starts
finds that value.

A make a recipe starts runs under the command line of the make that started it.
Every process a step starts has `MAKEFLAGS` in its environment as make writes
it — the flags, then each assignment — and `om make` takes what it finds there
as its own: the assignments, which its own command line overrides, and `-B`,
`-k` and `-i`. A switch, a parameter or a branched-on variable that a workflow line sets
therefore reaches every `$(MAKE)` beneath it. `MFLAGS`, `MAKELEVEL` and, but in a build that
follows ODK 1.7, `MAKEOVERRIDES` are there too, and `$(MAKELEVEL)` is a parameter whose default is 0.
An option the configuration gives every run itself (`MAKEFLAGS += -k`) is
declared (`run_options`), and one owlmake has not is refused by name.

A make a recipe starts in another directory (`cd diffs && make all`, `$(MAKE) -C
diffs all`) builds what that directory says. Where it has a Makefile of its own it is
a build of its own, with a plan file of its own beside it (`diffs/owlmake.yaml`):
`--regenerate` writes that one with the plan of the build that starts it, so neither
needs its Makefile. A rule for a pattern (`build-%`, by `cd sources/$* && make all`) has one
written for each such directory there is. The plan file at the root of a repository is that of its ontology
directory alone. A directory with neither a Makefile nor a plan file refuses such a
make, which is what make does, where a person may name a target of the repository
from any folder of it.

So is a make that names its file a build of its own (`$(MAKE) -f sub.mk part.txt`). Its
plan file stands in the directory it runs in and has the name of that file before its own,
`sub.mk.owlmake.yaml`, and says which file that is (`build_file: sub.mk`, or
`../shared.mk` as the make names it). A Makefile at the root of a repository besides the
one in `src/ontology` is such a build too: `Makefile.owlmake.yaml`. A make that is given
several files reads one after the other, and they are one build
(`build_file: [a.mk, b.mk]`, in `a.mk,b.mk.owlmake.yaml`). The name of the plan file says
the folder of a file that is in another one, so `a/x.mk` and `b/x.mk` have one each:
`a+x.mk.owlmake.yaml`, and `up+shared.mk.owlmake.yaml` for `../shared.mk`.

Under `-i` make goes on past a line of a recipe that fails with the next line, and
not with the rest of that one: `cp a b && cp c d` is one line, and as two lines it
is two. A target's steps are those of all its lines, so the plan says where a line
ends, wherever another line follows one that can fail: the file has a list for each
line (`steps: [[a], [b, c]]`). The build of a run without `-i` stops at the first
step that fails, whichever line it is of.

A recipe may give such a make another value for a variable the configuration
assigns: `$(MAKE) check TSV=data.tsv`, UBERON's `CLEANFILES=…`. The value is
written in the configuration, so it is declared parameter space like a switch's
other value: ingest resolves the configuration under each set of values its
recipes give (with what the make running the recipe was given), the plan lists
each set (`recipe_assignments`), and a target that comes out differently carries
the set as a branch. The make the step starts builds under that set. So it is for a
variable a conditional tests (`$(MAKE) sub.txt F=b` with `ifeq ($(F),b)`), and where that
conditional gives a parameter its value, the parameter says what its default is under the
set (`defaults_given`). A value made
of the files a pattern names (`$(MAKE) check FILES="$^"`) is stated as the
pattern (`each:`), and its names are read when the plan is resolved, as any
listing's are. A value no recipe gives is still refused by name.

So it is with the lines of the repository's own scripts and workflows: the shell
scripts at its root and beside the build configuration, and each `run:` of
`.github/workflows`. uPheno releases by `prepare_release.sh`, which runs `./run.sh make
prepare_release_customised SHARED_ROBOT_COMMANDS="unmerge -i …"`: a variable that puts
commands into three recipes. A value written there is read as one in a recipe is, the
plan lists the set, and a run that gives it is built under it. A line whose value the
shell works out (`NAME=$1`) states none. The file states the sets, and it is what a build
goes by: the scripts are read when the plan is written, and at no other time.

So it is, too, with what the recipes of one build give a make they start for another
(`$(MAKE) -f sub.mk out.txt X=b`, `$(MAKE) -C deep X=b`), which hands on what it was given
itself. Ingest reads them off the configuration of the repository's other builds, whichever
of them it is writing the plan of, and that build's plan lists the sets.

A target may differ under such a set by a switch as well, as uPheno's do by `PAT`. The set
then has a branch of the target for each value of the switch (`assigned` with `under`). So it is
where a target differs by a parameter: the set has a branch for each case of it (`assigned` with
`given`).

A run that names a variable without the blank its value ends with gives such a set too, where the
blank decides more than a step, and where it is the value of one half of a conditional alone.

**P4 — Determinism.** Same plan plus same run inputs ⇒ same bytes. Anything else
that changes output is a bug.

**P5 — Honesty.** No silent skip. A check that cannot run **fails**. A step in
the plan **runs**. A declared file that is missing is an **error**, not a filter.

**P6 — Plan time.** Writing a plan runs nothing the build configuration names.
The plan stands in for the Makefile, so a build from it runs each command when
`make` would: a `$(shell …)` on a recipe line when the recipe is about to run,
before its first step; backticks when their line runs; an immediate (`:=`)
assignment once, when the build starts. So does a line that is a command alone
(`$(shell mkdir -p tmp)`), which is to print nothing (`prints_nothing`) and runs
under the values of the switches whose conditionals it stands in (`under`). The
plan records the COMMAND — a `capture` step of the target, or the plan's
`captures` — and never what it printed on the day the plan was written.
A `$(info …)` or `$(warning …)` line is one of the plan's `captures` as well: its text is
a `message`, printed as the build starts. Where a conditional tests a parameter, a message or
a command alone says the cases it is for (`given`). A message no plan can state
(`$(info $(MAKEFLAGS))`) is left out, and ingest says so: it makes no file, so it is no
reason to refuse a build.

`$(MAKEFILE_LIST)` is the files read so far, by name. A recipe may print the names or
take their folder. One that opens a file of them fails its own target by name, since a
build from the plan alone has none.

A rule may wait for one of those files, or for the ODK yaml (`x.txt: Makefile`), to be
carried out again when the build changes. The plan states its own file there
(`needs: [../../owlmake.yaml]`), since the plan is the configuration once it is written.

There is no exception: ingest starts no process, and it does not read which
files a pattern names either. Where the plan's SHAPE depends on which files
there are — a prerequisite list, the input paths of a step, the targets of a
rule — a path listing (`$(wildcard PATTERN…)`, or `ls PATTERN…` with or without
`| grep -v TEXT`) is answered with the PATTERN. The file states it (`each:`)
with what is made from each file it names, and the files are read when the plan
is resolved, so a file that appears or goes is in the next build or out of it
and the file is as it was written. The configuration file's digest is the one
thing ingest reads off the tree. A listing a recipe line holds is read when the
recipe runs, in either spelling, and so are the names a function made of one
where they stand as text in a command, and how many there are (`$(words $^)`). The first of a
pattern's names, or the last (`$(firstword $(wildcard *.in))`), is a list of one that the file
states with the pattern (`only: first`).

The words one file holds are such a list too, `$(shell cat names.txt)` or
`$(file <names.txt)`: ZP keeps the names of its patterns in one. Where something is made of
each word, the file states it (`each: '{words:names.txt}'`) and the words are read when the
plan is resolved, so a curator who adds one has it in the next build. Of a step's own words,
such as an option repeated for each (`--link-annotation dc:source $(url)`), the file is read as
the recipe is about to run, since a target may need it. A name that is one word of a file is a
reference to it (`{file:version.txt}`), and is refused by name where the file holds several.
The words in another order (`$(sort …)`), the folder one of them names, and the files of a
pattern that a file holds (`$(wildcard $(shell cat F))`) are refused by name too.
`$(file <NAME)` as text of a recipe is the text of the file as the recipe starts.

What a file cannot state that way refuses the plan by name (P5): a conditional
on a listing, since which rules exist would depend on the files; a count of the
names anywhere but in the text of a recipe; a pattern outside the repository; a pattern that
names a directory; two places among a target's prerequisites that may name one file; a folder make looks for files
in (`vpath`, `VPATH`). So does any other
command where a target's name, a prerequisite, a conditional or a step's path
would depend on it. Do not add another kind of answer for one repository's
command: report the line.

The test is the acceptance test with the world moved on: plan a repo, move the
Makefile out, change what its commands read and which files its patterns name,
build, and get what `make` gives for the changed tree. A plan that differs when
only the files and the clock differ holds a value that was read at ingest and
kept.

## What goes in `owlmake.yaml`

**A repository's `owlmake.yaml` holds what that repository decided, and nothing
else.**

The test for anything in the file:

- Is it explicit in the repo's own configuration — a setting in its
  `<id>-odk.yaml`, or a rule the repo wrote itself in its `<id>.Makefile`? Then it
  may be explicit in `owlmake.yaml`.
- Otherwise it is standard behaviour — what ODK's *generated* `Makefile` does for
  every repo with that configuration — and it is **built into owlmake**, not
  written into the file.

The generated Makefile carries no information. It is a function of the ODK yaml
and the ODK version and of nothing else, so recording what ingest finds in it
writes down the *expansion* of a repo's decisions in place of the decisions. The
cohort ontology is the measure: three imports, five template components, four
subsets and one override of the component rules came out as a 1,917-line plan, of
which about forty lines were anything the repo had chosen. Nobody can review
that, and nobody should be asked to commit it.

So the file's top-level keys ARE the repository's options — `release_artefacts`,
`import_group`, `components`, `report`, … There is no `config:` wrapper:
an option and any other key of the file are the same kind of thing, something the
repository said. What it builds in a way of its own goes under `targets`, as
resolved targets (target / needs / steps) in owlmake's own vocabulary — not as
rules with recipes, which would make the generated file's variable names
(`$(ROBOT)`, `$(ANNOTATE_CONVERT_FILE)`) a permanent part of what repositories
commit. An entry replaces the standard target of its name or adds one; `extends`
makes it add its `needs` to the standard target instead; `when` names the rebuild
switches it exists under. An import, a mirror or the pattern products built the
repository's own way are recorded under `imports` and `dosdp`: owlmake builds
those with its own engines, so they are not targets. Where any of these takes
every file of a folder, it states the folder's pattern and what is made from a
name — `each: ../patterns/data/default/*.tsv`, `as: '{each:path}'` — and never
the names there were on the day it was written.

Where one rule makes a target for each of several names the repository lists
itself — a term file for each import — the file states the targets once:
`each:` the names, `as:` the target made for one, with `{each:name}` where the
name stands and `{each:NAME}` where it does in capitals (`plan::names`). That is how
the file is written, not something a build resolves: reading the file gives one
target for each name before anything else reads it, and the plan holds every one.

Imports are stated so too, and in parts: the entries of `imports` with one `id` are
one import, and each of its fields is in one of them. What all of them have alike is
then stated once, for all their names, and what one has of its own beside it. No entry
overrides another: a field stated twice is refused by name.

What fits on a line of 120 columns is written on one, a list in brackets and a map in
braces; each target and each of several steps opens a line of its own (`spec::yaml`). A
step that is a command line a shell runs, and says nothing else, is written as the line
(`- cut -f1 a.tsv > a.txt`).

Every path of the file is from the directory the build runs in (`src/ontology`),
as the commands the file holds name it: a target is `imports/ro_import.owl` in
`target`, in `needs` and in a step's command alike.

The file a target's first step reads, its `input`, is the first of its `needs` that is
not one of its `order_only`. The file says so of a target whose input is another file, and
`input: null` of one that has none though it needs one.

There is ONE kind of file. Anything else it states — a `version`, an
`ontology_iri`, `default_targets`, the output conventions it emulates — overrides
what the standard build derives, so a file states as little or as much as it
likes and reading it never has to guess which of two shapes it was given. A
repository whose build is ALL its own (EFO's hand-written Makefile) has no
standard build to lean on: its file says `use_builtin_rules: false` and states
everything, and an option of the standard build is refused there because
nothing would read it. An unknown key is an error in either case.

"Its own" is measured, not declared: the file is written by planning the
repository from the built-in rules alone and again with the rules it wrote, and
keeping what differs. That catches what reading its `<id>.Makefile` for targets
would miss — a standard target that came out differently because the repository
reassigned a variable it reads (CL appends to `RELEASE_ASSETS`). It also catches
what its rules decide beyond their targets: the switches they test, with the
values the repository gives them (`gating_flags` — UBERON's `BRI = true`), and
the targets they reach only as intermediates (`transient_targets`). A recorded
target is a rule of its own, so without those two the file alone would lose the
switch's default and keep every intermediate.

### The file and the resolved plan

"The plan" everywhere else in this document is the **resolved plan**: the
built-in rules for the behaviour set the file names, plus what the file itself
says, with the file's own rules winning where both name a target. That is what
the executor obeys, and every principle above is a statement about it — it names
every path, it records which steps exist, nothing in it is inert.

`owlmake.yaml` is the resolved plan's **source**, and resolving it is a pure
function:

- The standard build is owlmake's own: one set of rules (`odk::builtin`), as ODK
  1.5 to 1.5.4 generate them, as ODK 1.6 and 1.6.1 do, or as ODK 1.7 does. The file
  says which it is written against, `standard_build: odk-1.5` or `odk-1.7`, and a
  file that names none has `odk-1.6`. The key decides the options there are and the
  rules they resolve to, and nothing else does: `emulate_odk_version` and `emulate_robot_version`
  are the output conventions — the bytes the artefacts carry, `[Instance]` frames
  and the prefix map among them — and are plain options of any file, defaulting
  to owlmake's own conventions; they select no rules. Same file, same owlmake,
  same run inputs ⇒ same bytes.
- `--plan-only` prints the resolved plan. Reviewing what a build will do never
  requires reading owlmake's source.
- A configuration option with no built-in rules yet **fails by name** (P5). It is
  never skipped, and it never falls back to replaying a generated Makefile.

### How built-in behaviour is built in

As **rules, as data**: one function from a repo's configuration to the rule
model the planner already consumes — targets, prerequisites, recipes — with the
recipes written in owlmake's own command language. Where the generated Makefile
loops over imports, components or subsets in its template, that function loops in
Rust. Everything downstream is the one existing path: the same recipe parser, the
same planner, the same executor.

It is one function for the three standard builds. Where one of them has another rule
than the others, the function asks which build it is adding the rule for
(`Config::is_1_5`, `Config::is_1_7`) and states each there; a rule that asks nothing is
the same in all. What only the `odk-1.5` build has, the function calls from
`builtin/odk_1_5.rs`. An option only some of the builds have is named in
`OPTIONS_OF_SOME_BUILDS`: ingest leaves it out, as the ODK release without it ignores it,
and a file of another build that states it is refused by name.

The variables those rules define are the vocabulary a repository's
`<id>.Makefile` was written against, and they stay LAZY — a list defined in terms
of the list before it — because such a file extends their inputs after the fact.

Not any of these, each of which has been proposed and turned down:

- **Steps built by hand per target.** A second implementation of what the
  planner already derives from rules, which bypasses exactly the knowledge that
  makes builds come out identical — import seeding, mirror pinning, the rebuild
  switches, transient targets. See "Two shapes most defects turn out to have".
- **An embedded Makefile or template text.** The rule model is data; producing it
  needs no Make syntax and no template language inside owlmake.
- **Shorthand the serializer expands** — a "standard block plus deviations",
  dropping targets that equal a default. That hides the graph in the file format
  instead of putting the behaviour where it belongs. (Targets stated once for
  several names are not this: each is in the file, under its name.)
- **Shortening the replayed plan** — folding bookkeeping steps, dropping inert
  targets, compacting argument lists. It makes a file that should not exist
  smaller. (The planner does record what a recipe's tail DOES rather than how it
  staged it, and drops the targets that install ROBOT's plugins; that is so the
  oracle below can compare exactly, not to save lines. What a build says of itself is
  a target like any other: `help` prints the generated text, `odkversion` the release
  the build follows and owlmake's version for each tool, `config_check` that the build
  is in step with its options, which it is resolved from each time, and `update_repo`
  runs `om update-repo`.)
- **A repository's own rules kept as rules** — targets, prerequisites and recipe
  lines with `$(VAR)` references, in the file. It handles a variable append
  without effort and commits the generated file's language for good. Measured
  over six repositories' own Makefiles (about 2,300 lines, 330 targets), a
  standard variable is reassigned five times in all; the rest is whole targets and
  prerequisites added to `test`, which resolved targets and `extends` cover.

Ingesting a generated Makefile stays, in two roles only. It is the **migration
tool**: read a repo's ODK yaml and its own `<id>.Makefile`, write the short
`owlmake.yaml`. Where the generated file differs from what the standard build
generates for that configuration only in the rules of some targets — recipes the
repository changed in it (CL's), or rules it added — those rules are the
repository's own, as its `<id>.Makefile` is, and the short file states their
targets under `targets`; where it differs in anything else, say what differs and
write the build as the repository's own (`use_builtin_rules: false`, every
target stated). And it
is the **oracle**: for any configuration, the built-in rules must
resolve to the same plan as ingesting the Makefile ODK generated for it
(`odk::builtin::differences_from_generated`).

`tests/builtin_rules.rs` holds both halves up. Its fixtures are generated by
ODK's OWN generator (`scripts/gen_odk_fixture.sh <name> <config.yaml>`, with
`ODK_FIXTURE_VERSION=1.7` for the `odk-1.7` build and `ODK_FIXTURE_VERSION=1.5.4` for
the `odk-1.5` build), so the
expected side is never written by hand; add one for any option you touch, for each
build that has it. It
then writes each fixture's `owlmake.yaml`, takes the Makefile, the repository's
own rules and its configuration OUT of the tree, and requires the same plan from
the file alone — and, with `OM_ORACLE_REPOS` naming working repositories, does
the same over a linked copy of each. What the fixtures taught, so that nobody
learns it twice: in ODK's template `x is defined` is ALWAYS true (an unset group
is `None`, which is defined) and only `is not none` tests anything; an option
turned off leaves its variable UNDEFINED, so recipes naming it name nothing;
`.PRECIOUS` lines decide what the planner treats as an intermediate;
ODK's `robot_report` (owlmake's `report`) is a plain dictionary, so a configuration that states any of it
gets none of the config class's defaults, though ODK 1.7 gives it each default it
does not state; of two pattern rules that fit a name alike the first is used, so
the order the function adds them in is part of the build, and 1.7's is another; the
switches of the `odk-1.5` build end in a blank (`IMP = true # …`), which `ifeq ($(IMP),true)`
tells from `true` and `ifeq ($(strip $(IMP)),true)` does not; and
ODK ignores a key it does not know, where a committed `owlmake.yaml` refuses one.

## What a tool gets wrong

**owlmake gives the correct result. It gives a tool's wrong one only in a build
whose plan emulates an ODK release whose tool has that fault**
(`emulate_odk_version`, `emulate_robot_version`)**, and every fault it reproduces
is in one list**, `src/emulation/list.rs`.

A tool is wrong where it loses a statement, changes what the ontology says, writes
a file that is not valid for its format, refuses a valid input, or answers at
random. The order of lines, the numbering of unnamed things and the layout of a
file are conventions and no faults: owlmake has the tool's.

- **Code asks the list and never a release.** What reproduces a fault stands under
  `Behaviour::NAME.is_reproduced()`, and the entry of that name says which tool has
  it, in which releases, what the tool does and what owlmake does without
  emulation. So the list cannot fall behind the code. A person reads it as
  `docs/emulation.md`, which is made from it.
- **A release is entered for a fault once its tool was run and seen to have it.**
- **A difference where the tool is wrong is no question for the owner.** owlmake's
  result stays and nothing is done, or a repository that emulates a release needs
  the tool's bytes and it becomes an entry in the list.
- A test that holds owlmake to a tool's bytes on an input the tool spoils states
  the release it emulates.

## owlmake ships nothing

A repo built with owlmake has no ROBOT, no ODK, no Java, no `dicer-cli`, no
`dosdp-tools`. The single `om` binary is all there is, and it bundles no
third-party binary: `om report` IS the reimplementation of `robot report`, and
`sed`, `grep`, `comm`, `jq` and `sssom` are owlmake's own code too.

So there is no category of "tools we have" as against "tools we must write":
**every tool an ODK recipe invokes has to exist as owlmake's own
reimplementation, or the check does not run.** In particular, interpreting a
repo's recipe rather than reimplementing its QC does not avoid a
reimplementation — a recipe reading `$(ROBOT) report …` resolves `robot` to `om`
and lands on owlmake's own report. Interpretation decides only *which* owlmake
code runs, and in what order.

The one boundary: a repo's **own** scripts (MONDO's Perl, EFO's Python) are repo
content, not ODK tooling. They run; an interpreter is an ordinary environment
dependency. owlmake names them in `requires` and otherwise leaves them alone.

What such a script starts is still owlmake's. **A program called `robot` is
owlmake's ontology command however a step reaches it, and one called `owltools`
is owlmake's `owltools`**: bare or by a path (EFO commits `bin/robot` and
`bin/owltools` and names them `../../bin/robot`, `../../bin/owltools`), as a
command word, in an assignment ahead of a command (`ROBOT=$(ROBOT) python3 …`),
in an assignment of the run, in the test of a branch, by a name the shell puts together
as the line runs (`$$B/$$t`, told apart by a word owlmake puts ahead of it), as a path
that a script is given (`python3 x.py ../../bin/robot`), and through the launcher a
repository holds, whose `java -jar robot.jar` or `java … owltools.cli.CommandLineInterface`
is this binary. Every shell a step starts is made in one place
(`build::recipe::step_shell`), which is what gives it owlmake's commands under
those names. A route that reached the machine's ROBOT or OWLTools would be a
build that needs them again and does not say so.

What a script starts is not in the text of a step. On Linux the system says it: a step's
shell runs under a thread of owlmake's that is told of each program a process of the step
starts, before the program does anything (`build::watch`), and one that is called `robot`
or `owltools` is owlmake's from there on, however the script came to it. The step is
refused by name where owlmake cannot take its place: what `sudo` is to run for someone who
is not root, and a file with no `#!` line that `bash` would read by itself. Nothing a recipe
says of a command that fails (`|| true`, `-i`) makes such a step go on. A path that is only
read or printed stays the path it is. Where the system says nothing (macOS, Windows, a
container that forbids it), a step that hands over to a script is refused if the repository
holds such a program that is not ROBOT's or OWLTools' launcher. So is a step that runs a
program that traces what it starts itself (`strace`, `gdb`), as a process is traced by one
other alone; where there is no such program it runs as anywhere.

A recipe may read a file of the ODK's image where the image has it, and no machine that
builds with owlmake has that folder (`build::image`). The extended prefix map and the
profile of the standard report are owlmake's own bytes, whichever release's folder the
recipe names: the map is that of the release the build writes as. A plugin of ROBOT's is
none: owlmake loads no plugin, and runs the commands of ODK's plugins, and of the others
`om plugins` lists, itself. So `all_robot_plugins`, which a workflow runs ahead of a plugin's
command, writes no jar: it says which plugins those are, the ones the repository names
(`robot_plugins`) or keeps in its `plugins` folder among them, and it fails for one owlmake
does not know. A build that asks for the file of a plugin is refused by its name, and a
rule that only waits for plugins is built without them. A jar the repository wrote a rule
for is no plugin but a target of its build, in the folder of the plugins too.

Two scripts of a repository's are owlmake's too: the OBO stanza filter and the ID
range check. A file called `obo-grep.pl` is owlmake's `obo-grep` bare, by a path
(`../scripts/obo-grep.pl`) and handed to `perl` (MONDO's
`perl ../scripts/obo-grep.pl`): the copy a repository commits is not what runs.
A file called `validate_id_ranges.sc` handed to `amm` (`amm
../scripts/validate_id_ranges.sc x-idranges.owl`, in repositories an ODK 1.5 set
up) is owlmake's check that no two ranges overlap. Every other use of `perl` and
of `amm` is the machine's.

## A number is only as good as what it was measured over

Parity work is measurement, and a measurement that is wrong in the safe-looking
direction is worse than no measurement: it reads as progress. Four hazards
account for every bad number this project has produced, and each one defeats the
guard for the hazard above it — so all four have to hold at once.

**Derive the comparison set; never curate it.** `om make --list-targets` prints
what the repo can build. A hand-written list of files becomes the definition of
"done", and the targets outside it are exactly where the defects sit: UBERON's
42 bridge targets sat outside its list at **0 of 42** identical, hiding five
distinct defects including a rule-language construct that never fired at all.
Do not treat a *goal* as the surface either — `all_assets` does not reach every
target a repo declares. State the surface with every number.

**A file neither side rebuilt matches vacuously.** Both are reading the same
committed bytes. Time every file against its own tree's checkout instant and
report a carried file as carried, not as agreement.

**A step's closure is whatever the tree held when it ran.** This defeats the
staleness check above, which asks whether a file was rebuilt and not whether its
inputs were the same when it was. Two builds of one step, both fresh, both
correct, are still not comparable if a shared input changed between them — so
build both sides in the same order, from one tree, and measure once.

**A binary that does not match its source invalidates the run, in either
direction.** Rebuilding while a build is in flight has twice produced a
confident wrong verdict here: once judging a correct fix broken because the
binary predated it, once nearly rejecting a correct fix because a replaced
binary made `/proc/self/exe` resolve to `… (deleted)` and broke every recipe
that spawns a second command. Prove the code is in the binary before believing
a failure — functionally where a token is not a literal.

And two rules about what to conclude:

- **A target absent from both sides needs a reason, not a tick.** It can mean the
  recipe correctly produces nothing, or that the build died leaving no error and
  no partial file. A comparison that walks the files present in both trees cannot
  see the second kind at all.
- **"The reference is non-deterministic" is a measurement, not an explanation.**
  Run it two or three times on identical input and show it disagrees with itself.
  The same command can be reproducible on a small input and not on a large one,
  so one file proves nothing either way.

### Two shapes most defects turn out to have

- **A mechanism exists and a second code path does not know about it.** A gap
  check that does not consult the resolver beside it; a debug flag instrumenting
  one of two routes; a boundary rule implemented for one operation. These rarely
  surface as a wrong value — they surface as a hard failure, or as an absent log
  line, and that second form is the dangerous one because it makes a true
  conclusion look proven by an instrument that could not have shown otherwise.
- **State attached to a document that some operation invalidates or never
  establishes.** Verbatim source blocks replayed after a filter dropped their
  subject; a marker derived from a directory that cannot tell a cache from a
  declared intermediate; a numbering pass whose axiom coverage silently omits a
  construct. The design question is not "does this state survive a write" but
  **what operation makes it a lie, and does the carrier know**.

When a rule is right for one command, ask which other commands it is right for
before implementing it once. `tests/architecture.rs` is where that question gets
a permanent answer.

## The tests that hold this up

- `tests/plan_only.rs` — plan a repo, **move its Makefile out of the tree**, and
  run the same things again. This is the acceptance test; a green suite without
  it proves nothing.
- `tests/plan_time.rs` — over every repository under
  `tests/fixtures/plan-time`: writing a plan leaves the tree as it was; the plan
  is byte-identical after the contents of files change and after files a pattern
  names come and go; and the plan alone, built after they change, writes what
  GNU Make writes (`scripts/gen_plan_time_fixture.sh` records that).
- `tests/architecture.rs` — the Makefile/ODK-yaml name may appear only in
  `src/odk/`; nothing under `src/odk/` starts a process; an environment variable
  that changes output must be a plan field;
  there is no second QC implementation.
- `spec.rs::round_trip_tests` — `Plan → Spec → Plan` is the identity, so a field
  ingest computes and execution reads cannot be forgotten by the serializer.
- `spec.rs::format_floor_tests` — the plan schema is digest-pinned, so changing
  it forces a decision about `PLAN_FORMAT_MIN_VERSION`.

A guard that has never been seen to fail is a guard whose failure mode is
untested — it may be passing because the bug is absent rather than because it
can see the bug. Reintroduce the defect, watch the test name it, then put it
back. That is what makes the guard evidence rather than decoration.

### Running them

The whole suite is slow to run locally, and CI runs all of it on every pull
request and every push to dev: the library's own tests in the debug build, and
the files under `tests/` with `--profile ci`. That profile is the debug build with
optimisation, its debug assertions and overflow checks on: the tests run several
times faster in it, and it takes minutes to build, so it is for CI. Run only what
bears on your change:

- **While you work**, run the tests for the code you touched, by name:
  `cargo test --lib odk::makefile::` or
  `cargo test --test recipe a_failed_command`. To see whether it compiles, use
  `cargo build`, not a test run.
- **To see a new test fail**, break the code, run that one test, put the code
  back, and run it again. Only that test.
- **Before you commit**, run the tests for the modules you changed and the one
  or two files above that cover them, once.
- **Never run plain `cargo test`** (every suite), and do not run anything again
  after a change to comments, docs or a commit message.
- **After that, leave it to CI.** If CI fails, run only the tests that failed.

A change of a few lines needs a few seconds of tests, not a full run.

The same goes for builds. Use the debug build (`cargo build`, `target/debug/om`)
for anything small. For a run over a real repository that needs an optimised
binary, build `cargo build --profile fast` (`target/fast/om`): after a one-line
change it rebuilds in about 20 seconds. Do not build `--release` locally. A
release build compiles the whole crate again after any change, which takes
about 11 minutes in CI. Releases are CI's job.

## There is nothing in the wild

owlmake is an experiment. **There are no committed plans anywhere, no
collaborators, and no repository depends on it.** Every `owlmake.yaml` that
exists was regenerated from an ODK repo minutes ago and will be regenerated
again.

So backward compatibility is not a constraint, and treating it as one costs more
than it saves. When a better shape presents itself:

- **rename, restructure and delete plan fields freely.** No aliases, no
  migration shims, no "accept both spellings for now". A compatibility path
  carried forward is permanent confusion bought with nothing.
- **change command behaviour to match ROBOT**, where ROBOT is right, without staging
  it. If owlmake currently does the wrong thing, the fix is the whole fix.
- **do not add a deprecation cycle.** Delete the thing.

Two pieces of machinery survive this, for reasons that are not compatibility:

- `PLAN_FORMAT_MIN_VERSION` and `spec::schema_digest` — the digest test exists so
  that a schema change is *noticed*, not so old plans keep loading. It caught a
  new `StepSpec` variant arriving on a merge, which is the job. Keep the floor
  honest; "Versions" below says when it moves.
- the `tests/architecture.rs` allow-lists — they guard invariants (the plan-flow
  boundary, determinism), not versions, and those matter regardless of who is
  downstream.

The corollary for judgement: prefer the change that leaves the codebase in the
state you would design from scratch, not the one that minimises churn.

### Comments

Although we functionally mirror other tooling, this tooling may not be relevant 
forever and we need to assume owlmake will be from the perspective of our comments
(because we ARE owlmake). So code comments should be written as if owlmake is the
main tooling that exists. Describe OUR behavior, not how it relates to other tools.

Also, don't describe in comments how we achieved our current behavior (e.g. explaining
how old versions of owlmake broke something and how we fixed it). This is completely
irrelevant as old versions of owlmake were never deployed. We just describe what we have
now.


### Commit messages

**Do not take the style from the existing log.** Most of it was written by
agents and none of it is a model to copy. Two habits in there to avoid
specifically: subjects written as aphorisms or as invariants that now hold
(`A file the build reads is named by the plan`), and subjects written as a
lowercase area prefix plus a declarative clause (`query: a path drives the row
order`). Follow the rules here instead.

Write the subject in the imperative, naming concretely what changed:
`Match ROBOT on --input-iri, unmerge, query format, GCI reification and owl:Thing`.
If one commit touches several areas, list them.

The body says what changed and why, and ends with the evidence: the artefacts
compared, the tool and version compared against, and the byte counts before and
after. Numbers must be ones actually measured — see "A number is only as good as
what it was measured over".

Unlike code comments, a commit message IS history, so it may name other tooling
and say what the behaviour used to be. That is the one place the Comments rules
above do not apply. Keep it proportionate: a one-line fix does not need ten
paragraphs.

### Versions

Releases follow semantic versioning. While the major version is 0, the minor
version is the one a breaking change moves.

- **A release that breaks what the previous one accepted bumps the minor**
  (0.5.3 → 0.6.0). Breaking means an `owlmake.yaml` the previous release wrote
  is refused or read differently — a key removed, renamed or given another
  meaning — or a command, an option, or a function of the Python or npm package
  is removed or renamed.
- **Everything else bumps the patch** (0.5.0 → 0.5.1): a new key, option or
  command, and a fix, including one that changes the bytes a command writes so
  that they match ROBOT or make.
- **A minor release sets `PLAN_FORMAT_MIN_VERSION` to itself**, so an older
  build given a newer plan names the version to move to. Within a minor
  version the floor moves only as `plan_schema_is_pinned` asks: when an older
  build would read a new plan wrongly and not say so.

None of this limits what may change: plan fields are still renamed and deleted
freely. The number has to say when one was. Do not choose 1.0.0 unless asked.

A release is one commit, `Release X.Y.Z`, that bumps the version in
`Cargo.toml`, `Cargo.lock` and the two spec files under `crates/owlmake-py`,
and an annotated tag `vX.Y.Z` pushed once CI has passed on that commit.
