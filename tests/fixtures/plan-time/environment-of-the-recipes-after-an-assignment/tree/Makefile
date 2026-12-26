# A process has what a recipe assigns in its environment, in that recipe and in the ones
# run after it: where the run's environment has the variable, and where it is exported.
NAME = start
MADE = made of $(NAME)
ABSENT = start
export OUT_OF = out of $(NAME)
export GIVEN := start

out.txt: before.txt assigns.txt after.txt
	sh script.sh > $@

before.txt:
	echo "[$$NAME] [$$MADE] [$$ABSENT] [$$OUT_OF] [$$GIVEN] [$$ONLY_THERE] [$$TZ]" > $@

assigns.txt: in.txt
	$(eval NAME := $(shell cat in.txt))
	$(eval ABSENT := assigned)
	$(eval GIVEN += it's "added")
	$(eval ONLY_THERE := assigned)
	$(eval TZ := UTC)
	echo "[$$NAME] [$$MADE] [$$ABSENT] [$$OUT_OF] [$$GIVEN] [$$ONLY_THERE]" > $@
	date -d @0 >> $@

after.txt:
	echo "[$$NAME] [$$MADE] [$$ABSENT] [$$OUT_OF] [$$GIVEN] [$$ONLY_THERE] [$(NAME)]" > $@
	date -d @0 >> $@
