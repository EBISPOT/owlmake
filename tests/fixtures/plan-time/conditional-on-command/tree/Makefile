ifeq ($(shell uname),Linux)
EXTRA = linux.txt
endif

all: base.txt $(EXTRA)

base.txt linux.txt:
	touch $@
