# A misspelled key inside `import_group`, `report` or another option of the standard build is ignored without a word

Suggested priority: medium

## What happens

#739 is about the steps of `owlmake.yaml`. The options of the standard build have the same fault: a key inside one of them that owlmake does not know is dropped, and the build goes on as if it had not been written. `mirorfrom:` on an import leaves the import where it was downloaded from, and `fail_onn: none` leaves the report failing on errors.

## What should happen

The file is refused, with the key and its line, as it now is for a step. The ODK's own configuration file must still be read with keys ODK does not know, because ODK ignores them.

## Who is affected

Anyone who edits these options in an `owlmake.yaml` by hand. Files owlmake writes itself are not affected.

## How to reproduce

`owlmake.yaml`, beside `src/ontology/tiny-edit.owl`:

```yaml
id: tiny
report:
  fail_onn: none
import_group:
  use_base_mergin: true
  products:
  - {id: ro, mirorfrom: x}
```

`om make --plan-only` prints the plan and exits 0. None of the three slips is mentioned.
