X = a
Y := $(X)c
Z = 1

out.txt again.txt:
	echo "$(Y) $(words $(X))" > $@

ifeq ($(Z),2)
chain.txt:
	echo "handed on: $(Z) $(X)" > $@
else
chain.txt:
	echo "nothing handed on" > $@
endif
