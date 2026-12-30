# uPheno measured against make

obophenotype/upheno at `49b0483` built by `make` in `obolibrary/odkfull:v1.6` and
by `om make` from its plan file alone, with every written file compared byte for
byte. The tables, the reason for each difference and what was not measured are in
the pull request that added this folder. This folder holds what they were made from.

- `upheno/results/runs.tsv`: each run, with its line, exit status, seconds, peak
  memory and, for owlmake, the first 12 digits of the binary's SHA-256.
  `30c013924bfa` is the one binary of every run, built from commit 7c7743d0.
- `upheno/results/<case>.tsv`: every file either side wrote in that run, with its
  size and SHA-256 on each side. The state `by_chance` is a file that differs, and
  that two runs of ODK's own tools over one input write in two ways: the pull request that added this folder says how
  each was shown. A size is empty where ODK's file was cleared away before sizes
  were taken. The `only_odk` files in `tmp/plugins` are ROBOT's plugins, which
  owlmake does not have. A run with no table wrote no file on either side.
- `upheno/results/{prepare,test,s_obson}_two_odk_runs.tsv`: ODK's first run of that
  line beside its second.
- `upheno/results/dry-run.txt` and `dry-run-switches.txt`: the targets whose
  `om make -n` and `make -n` name other files, out of those of
  `upheno/harness/dry-targets.txt` and `dry-switches-targets.txt`.
- `upheno/harness/up-all-om.sh`: every run of owlmake's side, with one binary.
  `up-odk.sh`, `up-odk2.sh` and `up-om.sh` hold the lines of the workflow,
  `up-*.tsv` the others, `cases/` the edits made ahead of a curation case.
  `uptable.py` makes the rows of the pull request that added this folder, and `dryrun2.sh` and `drycmp3.py` the dry
  runs under combinations of the switches. What runs a line, the images, the proxy
  that gave both sides the same downloads, and `written.py`, which makes the tables
  here, are in `hpo/harness`.

The scripts are as they were run: they name the folder of the machine they ran on
(`/home/user/measure`). The logs, the built trees and the cached downloads are not
kept.
