ROBOT = robot
BASE = http://example.org/x

x.owl: x.ofn
	$(ROBOT) annotate -i $< -O $(BASE)/x.owl -V $(BASE)/releases/v`cat version.txt`/x.owl -a owl:versionInfo `cat version.txt` -o $@
