ROBOT = robot

all: edit-classes.txt

%.owl: %.ofn
	$(ROBOT) merge -i $< -o $@

%-classes.txt: %.owl
	grep -o 'X_[0-9]*' $< | sort -u > $@
