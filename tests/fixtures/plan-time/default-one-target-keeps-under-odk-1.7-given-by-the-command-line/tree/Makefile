# Under the make of ODK 1.7, a default that a line keeps to one target (`private`) keeps the
# variable from the processes of every target where the variable has a value, but for a target
# with a value of its own in a run whose command line gives the variable.
ODK_VERSION_MAKEFILE = v1.7

export AT = $@
keeps.part: private AT ?= default

NAME ?= plain
own.part: NAME = own
keeps.part: private NAME ?= default

out.txt: own.part keeps.part other.part in.txt
	cat $^ > $@

%.part:
	echo "$@: AT=$${AT-none} NAME=$${NAME-none}, reads '$(NAME)'" > $@
