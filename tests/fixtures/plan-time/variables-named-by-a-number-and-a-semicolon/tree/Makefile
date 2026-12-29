# A command line and an environment give a value to any name make reads: `1`, which a recipe
# reads outside a call as the variable of that name, and one with a `;`. In a call, `$(2)` is
# nothing where one argument is given.
a|b = own
greet = hello $(1), $(2)

out.txt:
	echo "[$(1)] [$(2)] [$(a;b)] [$(a|b)] [$(c<d)]" > $@
	echo "$(call greet,you)" >> $@
	echo "$(greet)" >> $@
