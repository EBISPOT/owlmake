export NAME = all
MODE = slow
out.txt: NAME = own
out.txt: MODE += and careful
out.txt:
	echo "[$$NAME] [$(NAME)] [$(MODE)]" > $@
# This one stands whatever the command line gives.
stands.txt: override NAME = stands
stands.txt:
	echo "[$$NAME] [$(NAME)]" > $@
other.txt:
	echo "[$(MODE)]" > $@
