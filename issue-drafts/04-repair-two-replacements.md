`om repair` picks another replacement than ROBOT where an obsolete term has two

## What happens

`X_5` is below an obsolete term that `X_2` and `X_3` are both given as replacements for. `om repair` puts `X_5` below `X_2`, and `robot repair` below `X_3`, the same in five runs.

## What should happen

Neither choice is wrong, so owlmake should make the one ROBOT makes: a repository that changes over gets another parent for the term otherwise.

## Who is affected

A repository that runs `repair` over terms with two replacements. None is known to.

Suggested priority: low

Compared with: ROBOT 1.9.11 (`obolibrary/odkfull:v1.7`), one file. Which rule ROBOT goes by was not looked into.
