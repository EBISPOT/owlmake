`om babelon` lacks three commands that builds run: `statistics`, `parse` and `translate`

## What happens

ODK's `babelon` has eight commands. `om babelon` has `convert`, `merge` and `prepare-translation`. A recipe line with another one goes to the machine's `babelon`, which is not there:

    /bin/sh: 1: babelon: not found

Three of the missing ones are in builds:

- `babelon -vvv statistics ../translations/hp-all.babelon.tsv` is HPO's target `babelon_stats`. It prints how many translations there are by language and status.
- `babelon parse crowdin_data/$*/hpo_notes.xliff -o $@` makes the tables of the HPO translations repository from the files of its translation service.
- `babelon translate …` is written by ODK for each language with `auto_translate: true`. It asks a paid service on the internet for the translations and needs a key for it.

The other two are `example` and `prepare-ontology-for-crowdin`.

## What should happen

`statistics` and `parse` run as owlmake's own commands. For `translate` there is a choice: write it, or refuse it by name when the plan is written and say that owlmake does not ask that service.

## Who is affected

HPO, for a target that a person runs by hand and no workflow does, and the HPO translations repository, which has a build of its own. No repository is known that has `auto_translate: true`.

Suggested priority: low

Compared with `babelon --help` in `obolibrary/odkfull:v1.7` (babelon 0.3.6), with the build files of HPO and of its translations repository, and with what `om make` says of a target for each of the three.
