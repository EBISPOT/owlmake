ONCE := $(shell no-such-program-of-owlmake-tests; echo after)

out.txt:
	echo "[$(ONCE)] [$(shell echo part; exit 3)] [$(shell no-such-program-of-owlmake-tests)]" > $@
