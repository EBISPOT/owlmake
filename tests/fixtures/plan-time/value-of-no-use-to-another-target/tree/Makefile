# A value that names no file is of no use to the target that needs one by it, and nothing to the
# others.
RES ?= /nowhere/res

out.txt: src.txt
	cat $< > $@

needs-it.txt: $(RES)/a.txt
	cat $< > $@

all: out.txt needs-it.txt
