# The `echo` of bash leaves a backslash as it is, and reads one where `-e` asks it to.
SHELL = /bin/bash

out.txt:
	echo "id\tlabel" > $@
	echo -e "id\tlabel" >> $@
	echo -n 'x\ny' >> $@
	echo "say; robot \t x | curl y" >> $@
