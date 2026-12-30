# MONDO measured against make

monarch-initiative/mondo at `fb49f93` built by GNU Make in `obolibrary/odkfull:v1.6` and
by `om make` from its plan files alone, with every written file compared byte for byte. The
tables, the reason for each difference and what was not measured are in the pull request that
added this page. This folder
holds what they were made from.

- `mondo/results/runs.tsv`: each line of each case on each side, with its exit status,
  seconds, peak memory and, for owlmake, the first 12 digits of the binary's SHA-256.
  They were built from 261d4228 (`dc9f589833c4`) and d517047b (`ffaa34eb9add`) of the branch,
  and wrote the same plan files.
- `mondo/results/<case>.tsv`: every file either side wrote in a line of that case, with its
  size and SHA-256 on each side. `chance` is a file that ROBOT, `kgx`, `runoak`, `sssom` or
  `babelon` writes differently each time it is run (`harness/chance.txt`), and `day` one
  that has the other side's digest once the day of the run in it is that side's.
- `mondo/harness/jobs/<case>.lines`: the lines of each case. `! ` ahead of one runs it
  whatever became of the one before, `$ ` is a preparation that is not measured, and
  `prep/` holds the edits made ahead of a curation case.
- `mondo/harness/job.sh` runs a case on one side over a clean copy of the tree, each line in
  a container of its own (`inside.sh`), and `manifest.py` lists what a line wrote.
  `queue.sh` runs the cases of a `.queue` file one after another.
- `mondo/harness/compare.py`, `table.py`, `day.py`, `watch.py` and `publish.py` compare the
  two sides, `binaries.py` the files of two binaries of owlmake's, `chance.sh`,
  `onlychance.sh`, `ttlnorm.py` and `uuidblocks.py` tell what is left of a difference
  between two runs of one tool, and `dry.sh` with `drycmp.py` compare `make -n`. `newom.sh`
  builds the binary from a commit, proves it is that commit's, and writes the plan files.
- `mondo/harness/proxy/`: the cache that gave both sides the same downloads.

The scripts are as they were run, but for the folder of scratch files: they name the folders
of the machine they ran on (`/home/user/mondo`), and the images need that machine's proxy
certificate as `keep-ca.crt`. The logs, the built trees and the cached downloads are not
kept. Other lines ran beside most of these on the four cores, so the seconds are longer than
those of a line alone. `void.txt` names the lines the machine spoiled, which were run again
in a case of their own.
