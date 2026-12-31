export
A = a
B := b
C ?= c
NOT-A-NAME = no
unexport B
out.txt:
	echo "$$A/$$B/$$C/$$VERSION" > $@
