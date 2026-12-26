PART ?= one
NAME ?= $(PART)-made
own.txt: NAME = own
own.txt:
	echo "own.txt [$(NAME)]" > $@
other.txt:
	echo "other.txt [$(NAME)]" > $@
out.txt: own.txt other.txt
	cat own.txt other.txt > $@
