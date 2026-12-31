Three small differences: `sssom parse` refuses a table that states no prefixes, `kgx` under ODK 1.5 has four columns too many, and one blank line under `merge-species -x`

## 1. `sssom parse` refuses a table that states no prefixes

### What happens

A mapping table may leave out the block that says what its prefixes stand for. `om sssom parse` then stops:

```
sssom: error: undeclared prefix in CURIE: APO
```

The `sssom` of ODK 1.7 knows the prefixes of the OBO ontologies by itself. It writes the set and states the prefixes in it. This is so for each of 20 OBO prefixes tried (APO, CL, GO, HP, MONDO, UBERON, …).

### What should happen

`om sssom parse` takes a prefix that the table does not state from the prefix map it already ships, and stops only where that has none either, as `sssom` does.

### Who is affected

uPheno has three such tables, `src/mappings/apo-go.sssom.tsv`, `apo-oba.sssom.tsv` and `apo-pato.sssom.tsv`. No rule of its Makefile runs `sssom parse` on them; one runs `sssom validate`, which refuses them in ODK 1.7 and in owlmake alike. #1255 is about another matter: which prefix map a build of ODK 1.5 uses.

## 2. `kgx transform` of a build that emulates ODK 1.5.4 has four columns too many

### What happens

The node table has `broad_synonyms`, `exact_synonyms`, `narrow_synonyms` and `related_synonyms`, as in ODK 1.6. The `kgx` of ODK 1.5.4 (2.4.2) has only `synonym`.

### What should happen

A build that emulates an ODK 1.5 release writes the columns of that release. This belongs with #1255.

### Who is affected

A repository of ODK 1.5 that runs `kgx`. None is known.

## 3. `uberon:merge-species -x` leaves out one blank line under emulation

### What happens

With `--extended-translation`, in functional syntax, the plugin of UBERON writes one blank line more than owlmake does under emulation of the same release. Every statement is the same.

### What should happen

Under emulation the bytes are the plugin's.

### Who is affected

UBERON uses the option, but writes RDF/XML, which has no such line. So nobody is known to be.

Suggested priority: low

Compared with: `sssom` 0.4.22 of ODK 1.7; `kgx` 2.4.2 of ODK 1.5.4; and the UBERON plugin with ROBOT 1.9.8 and 1.9.11, of ODK 1.6 and 1.7. Each was run on a small file.
