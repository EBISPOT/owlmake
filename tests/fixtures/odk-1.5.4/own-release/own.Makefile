## Customize Makefile settings for shared

# Every release product leaves out two upper-level terms.
SHARED_ROBOT_COMMANDS = remove --term BFO:0000001 --term BFO:0000002

# The release assets include a file the repository makes itself.
RELEASE_ASSETS += shared-terms.txt

shared-terms.txt: $(SRC)
	$(ROBOT) query --input $< --query ../sparql/terms.sparql $@
