# A line that comes to `$(error …)` where a variable is given no value.
$(if $(WHO),,$(error WHO is unset))

given = $(if $($(1)),,$(error $(1) is given no value))
$(call given,WHERE)

WHAT := $(or $(TASK),$(error nothing to do: TASK is unset))

out.txt:
	echo "$(WHO) $(WHERE) $(WHAT)" > $@
