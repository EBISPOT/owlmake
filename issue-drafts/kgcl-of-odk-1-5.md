`kgcl:apply` in a build that follows ODK 1.5.0 removes another definition than that release's plugin

## What happens

Where a term has two definitions, `kgcl:apply -k "remove definition for EX:0000001"` in a build that emulates a release takes one of them away. Which one is what the plugin in ODK 1.5.1 to 1.7 does: of `"first"` and `"second"` it leaves `"first"`. The older plugin in ODK 1.5 leaves `"second"`. owlmake leaves `"first"` for that release too.

The plugin of ODK 1.5 also refuses `remove synonym 'a' for EX:0000001` where the synonym has no language (`Synonym "a" not found`). The later ones remove it.

## What should happen

First decide whether this is worth having. If it is, a build that states `emulate_odk_version: 1.5.0` leaves the definition the plugin of ODK 1.5 leaves and refuses the synonym as it does, and both become entries of `src/emulation/list.rs` for ODK 1.5. The refusal is a fault, since the input is valid. Without emulation nothing changes: owlmake removes every definition the change is about.

## Who is affected

A repository of ODK 1.5 that runs `kgcl:apply` in its build and has such a term. No such repository is known: of the 13 of the ODK 1.5 series, only gallont and xpo are of 1.5 itself.

Suggested priority: low

## What it was compared with

`robot kgcl:apply` in the images `obolibrary/odkfull` v1.5, v1.5.1 and v1.6, on `tests/fixtures/emulation/inputs/terms.ofn`. The definition was removed three times in each image, with the same result every time.
