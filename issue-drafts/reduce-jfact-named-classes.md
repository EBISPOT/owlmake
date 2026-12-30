`reduce --named-classes-only true` with the jfact reasoner deletes every subclass statement between named classes

What happens

`om reduce -r jfact --named-classes-only true` leaves none of the subclass statements between named classes, the needed ones included. Of an ontology that says P and Q are below owl:Thing, R is below Q and S is below R, nothing is left. With hermit or elk all four statements are left.

What should happen

A statement is removed only where another way through the hierarchy says the same. `R below Q` and `S below R` are said in no other way, so they stay with every reasoner.

ROBOT loses the same four statements with jfact, and owlmake copies that on purpose. It is a fault of the reasoner ROBOT uses, not a rule of `reduce`: ROBOT keeps all four with hermit and with elk. By the rule that a correct result is not changed to match a tool that loses something, owlmake should keep them, as it already does for `reduce -r jfact` without the option.

Who is affected

Anyone who runs `reduce` with jfact and this option. No repository looked at for this work does.

Suggested priority: low

Compared with

ROBOT 1.9.11 from the image odkfull v1.7, on the four statements above: jfact leaves 0 in ROBOT and 0 in owlmake; hermit 4 and 4; elk 4 and 4.
