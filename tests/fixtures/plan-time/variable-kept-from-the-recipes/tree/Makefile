SECRET = assigned
export SHOWN = assigned
export MODE = plain
unexport SECRET NEVER

X = false
ifeq ($(X),true)
unexport MODE
endif

all: out.txt made.txt

out.txt:
	echo "[$$SECRET] [$$SHOWN] [$$NEVER] [$$MODE] [$(SECRET)]" > $@

made.txt:
	$(MAKE) inner.txt
	cp inner.txt $@

inner.txt:
	echo "[$$SECRET] [$$NEVER] [$(NEVER)] [$$MODE]" > $@
