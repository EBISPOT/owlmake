# A chain that writes its target before `--add-prefixes`

`Makefile` holds the two rules MONDO builds `mondo.owl`, `tmp/mondo.owl.ofn` and
`mondo.obo` with, over a small ontology (`in.owl`) and a small prefix context
(`prefixes.jsonld`):

- `x.owl tmp/x.owl.ofn` — one chain writes `x.owl` part way through, then adds
  the prefixes of `prefixes.jsonld` and writes `tmp/x.owl.ofn`.
- `x.obo` — reads `tmp/x.owl.ofn` back and writes it as OBO.

`robot-1.9.8/` holds what ROBOT 1.9.8 writes for `make x.owl x.obo`, run in the
`obolibrary/odkfull:v1.6` image. Three runs gave the same bytes.

- `x.owl` declares none of the added prefixes.
- `tmp/x.owl.ofn` declares all of them.
- `x.obo` has an `idspace:` line for each of them and writes its mappings with
  them (`OMIM:100100`).

`robot-1.9.8/converted.obo` is what ROBOT 1.9.8 writes for the same file made
and read back by two commands of their own, in the same image (two runs gave
the same bytes):

```sh
robot convert -i in.owl --add-prefixes prefixes.jsonld -f ofn -o tmp/x.owl.ofn
robot convert -i tmp/x.owl.ofn --check false -f obo -o x.obo
```
