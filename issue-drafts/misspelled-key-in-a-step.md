# A misspelled key inside a step of `owlmake.yaml` is ignored without a word

Suggested priority: medium

## What happens

owlmake refuses an `owlmake.yaml` with a key it does not know at the top level or in a target. Inside a step it does not: an unknown key is dropped, and the step runs as if it had not been written.

So a slip of the finger in an optional key changes what the build does and nothing says so. `recursve: true` on a `copy-file` step copies without `recursive`; `need: [b]` on a `rule` step makes a rule that needs nothing, which then runs on every build.

## What should happen

The file is refused, naming the step's target and the key, as it is for an unknown key of a target.

## Who is affected

Anyone who edits the steps in an `owlmake.yaml` by hand. Files owlmake writes itself are not affected.

## How to reproduce

```yaml
use_builtin_rules: false
version: "1"
targets:
- target: y
  needs: [b]
  steps:
  - {op: copy-file, src: [b], dst: y, recursve: true}
```

With a file `b` beside it, `om make y` copies the file and exits 0. Writing `need: [b]` in place of `needs: [b]` on the target itself is refused.
