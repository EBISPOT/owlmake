# HPO measured against make

obophenotype/human-phenotype-ontology at `c4d36cb` built by `make` in
`obolibrary/odkfull:v1.6` and by `om make` from its plan file alone, with every
written file compared byte for byte. The tables, the reason for each difference
and what was not measured are in #1089. This folder holds what they were made from.

- `hpo/results/runs.tsv`: each run, with its line, exit status, seconds, peak
  memory and, for owlmake, the first 12 digits of the binary's SHA-256.
  `1297bd4e5a0d` was built before the last fix of #1089. `dd4cd7f3bd50` has it, and
  ran the lines that fix bears on: `imports`, `definitions`, `case_importterms` and
  `full`. The seconds of `qc2` on ODK's side count a halt of the run and are no
  measure of it.
- `hpo/results/<case>.tsv`: every file either side wrote in that run, with its
  SHA-256 on each side. The state `by_chance` is a file that differs, and that two
  runs of ODK's own tools over one input write in two ways: #1089 says how each was
  shown. The sizes are empty, since the files were cleared away before they were
  taken. The `only_odk` files in `tmp/plugins` are ROBOT's plugins, which owlmake
  does not have. A run with no table wrote no file on either side.
- `hpo/results/dry-run.txt` and `dry-run-switches.txt`: the targets whose `om make -n`
  and `make -n` name other files, out of those of `hpo/harness/dry-targets.txt` and
  `dry-switches-targets.txt`.
- `hpo/harness/run.sh`: runs one line on one side over a clean copy of the tree, in
  a container, and records what it wrote. `hpo-*.tsv` hold the lines and the cases,
  `cases/` the edits made ahead of a curation case, and `lines.sh` and
  `case-imports.sh` run them. `table.py` makes the rows of #1089, `written.py` the
  tables here, `dry-final.sh` and `drycmp2.py` the dry runs. `proxy/` gave both sides
  the same bytes for each download, and `img/` are the images: ODK's own with the
  certificate of that proxy, and two with none of ODK's tools for owlmake.

uPheno's runs used the same scripts, with its own beside them in `upheno/harness`.

The scripts are as they were run: they name the folder of the machine they ran on
(`/home/user/measure`), and the images need that machine's proxy certificate as
`replay.crt`. The logs, the built trees and the cached downloads are not kept.
