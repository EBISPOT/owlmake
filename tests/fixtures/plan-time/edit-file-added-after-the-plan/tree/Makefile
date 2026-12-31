# A configuration that names no edit file (`SRC`) reads the one its rules name.
ROBOT = robot

all: t.owl

t.owl: t-edit.ofn
	$(ROBOT) merge -i $< -o $@
