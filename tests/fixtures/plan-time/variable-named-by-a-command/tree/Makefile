# Which variable that is depends on what a command prints.
ID_a = one
all: out.txt
out.txt:
	echo "$(ID_$(shell cat which.txt))" > $@
