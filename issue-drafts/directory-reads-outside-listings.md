# Ingest finds files by reading directories outside the listing mechanism, and a file of the repository's own keeps what it found

A plan that takes file names from a pattern (`$(wildcard …)`, `$(shell ls …)`)
records the pattern and the names it gave (`listings`, #148), and a build from
the plan reads the pattern again (#147). Ingest also reads directories in eleven
other places that go through none of that. Each finds files by a convention of
the standard build rather than by a pattern the configuration wrote:

| Where | What it finds | Where the result goes |
|---|---|---|
| `src/odk/planner.rs` `dosdp_spec` (two `read_dir`) | every pattern file under `<patterns>/dosdp-patterns`, every `*.tsv` under each data directory that has a pattern of its name | the `dosdp:` section: `templates`, and one `patterns` entry per table |
| `src/odk/planner.rs`, components | every `.owl`/`.ofn`/`.obo` under `components/` the configuration does not declare | the component list (`OTHER_SRC`) |
| `src/odk/planner.rs` `idranges_beside_edit_file` | the one `*-idranges.owl` beside the edit file | the ID policy a `mint` step names |
| `src/odk.rs` `find_edit_file` | `<id>-edit.obo/.owl/.ofn` | `edit_file` |
| `src/odk.rs` `scan_mirror_scripts` | `*.sh` scripts that fetch a mirror | where a mirror is fetched from |
| `src/odk.rs` (three more), `src/odk/workflows.rs` (two) | an ontology file to seed a plan from, workflow files | seeding, the emulated versions |

For a repository on the built-in rules these are read again every time its
file is resolved, so they follow the tree. For a file that states its build
(`use_builtin_rules: false` — CL, MONDO, OBA, EFO at the commits below) what
they found is written into the file and nothing reads the directory again.

## Not measured

This is from reading the code on `claude/issue-148-listing-record`. No
reproduction was built: I did not plan a repository, remove its build
configuration, add a pattern table or a component file, and compare a build
with GNU Make. For CL, OBA and MONDO the pattern directories are ALSO read by
`$(wildcard …)` in their Makefiles and so recorded as listings
(`src/patterns/data/default/*.tsv`, `src/patterns/dosdp-patterns/*.yaml`), which
would make a build notice a new table once #147 is in; whether every directory
in the table above is covered that way in any of the six repositories is not
established.

## Expected

One of: each of these reads goes through `gate::files_of`, so the plan records
the pattern and its names and a build checks them; or the result is shown to
be re-derived at every resolve on every route, the file of a repository's own
build included. `tests/architecture.rs::ingest_starts_no_process` pins how
many directory reads each file under `src/odk` has (`DIRECTORY_READS`), so a
new one cannot be added without that question being asked.

## Seen on

`claude/issue-148-listing-record`, in the commit that fixes #148 (code tip
3d045c2 before it). Repositories: CL 6f1366a, ECTO 1578d5e, EFO bf8123a, MONDO
73df374, OBA 0a8b7d8, UBERON c2b056a.
