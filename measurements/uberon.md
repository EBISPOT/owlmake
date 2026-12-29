# UBERON measured against make

Part 1 of #172: obophenotype/uberon at `edc9de0` built by `make` in
`obolibrary/odkfull:v1.7` and by `om make` from its plan files alone, with every
written file compared byte for byte. The tables, the reason for each difference
and what was not measured are in #1122. This folder holds what they were made from.

- `uberon/results/runs.tsv`: each run, with its line, exit status, seconds, peak
  memory and, for owlmake, the first 12 digits of the binary's SHA-256.
  `8cc9f8d41806` was built from `44036483` and `45fe429a4d38` from `ab896b6e`,
  both commits of `claude/measure-uberon`.
- `uberon/results/<case>.tsv`: every file either side wrote in that run, with its
  size and SHA-256 on each side. The `only_odk` files in `tmp/plugins` are ROBOT's
  plugins, which owlmake does not have. `own_views.tsv` leaves out the pages of
  `src/ontology/md` that are the same. `c1` and `c2` are Cell Ontology
  (`afd122b`), the others UBERON.
- `uberon/results/robot-lines.times`: the `robot` lines of the workflows, timed.
- `uberon/harness/run_line.sh`: runs one line on one side over a clean copy of the
  tree, in a container, and records the tree before and after. `cases.sh`, `own.sh`,
  `bridge_om.sh` and `robot_lines.sh` hold the lines, `preps/` the edits made
  ahead of a curation case, `compare.py`, `pr_tables.py` and `written.py` the
  comparison, `proxy/` the cache that gave both sides the same downloads.

The scripts are as they were run: they name the folders of the machine they ran on
(`/home/user/uberon-work`), and the images need that machine's proxy certificate as
`ca.crt`. The logs, the built trees and the cached downloads are not kept.
