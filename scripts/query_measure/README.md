# Notes and scripts of #1296 (work in progress, not to be merged)

Take this folder out of the branch before the pull request is merged.

`S` is a scratch folder of its own that holds `bin/` (the scripts here and the binaries),
`owl/{mondo,hp,uberon,cl,go,efo}.owl` (released files), `rep/*.owl` (25 released ontologies),
`repos/<repository>` (their query files), `log/`, `out/` and `queries.tsv`. The Python scripts
find it as the folder above their own; in the shell scripts it is `$S`. Paths written as
`${S:?...}` inside the Python and Java files stand for it and are to be filled in.

Binaries, all of `cargo build --profile fast`: `om-dev` is dev 99c82c13; `om-head` is 0986d18a;
`om-head3` is 33de8b1a.

- `run.py LIMIT_MB TIMEOUT command...`: seconds, peak MiB, exit.
- `all.py BIN OUTDIR JOBS LIMIT_MB TIMEOUT [ontology...]`: every query of `queries.tsv`;
  resumes where it was stopped. Used with 3 6500 150.
- `compare.py BEFORE AFTER`: two of those runs, and the queries whose answer differs.
- `timed.sh LIST`, `quiet.sh`, `reports.py OUT RUNS BIN...`, `medians.py TABLE`: the quiet timings.
- `chain.sh`: all of them after one another.
- `body.py`: puts the tables into the text of the pull request.
- `generated/`: the generators of queries, calls and documents, and the Java programs that ask
  ROBOT or Jena for many at once (`java -cp /odk/tools/robot.jar Rows.java q*.rq` in
  `odkfull:v1.7`, `/tools/robot.jar` in v1.6.1). `gen_order.py 100+N`, `gen_order_more.py SEED
  COUNT CLASSES gen_order.py [SHAPES]`: seeds 101 to 103 with 12, 20 and 35 classes and 140
  queries; 204 and 205 with 12 and 16 classes, 150 queries, shapes HIJ.

Tables: `all-*.tsv` is ontology, query, seconds, peak MiB, exit, digest of the answer;
`timed-*` and `reports-*` have the binary and the run before the seconds.
