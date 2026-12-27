# Text between quotes is a word given to a command, and no command: a message, or a
# program for `awk`, that has the name of a tool after a `;`, a `|`, a `&` or a `(`. A
# command in quotes, `$(…)` or the line `sh -c` is given, runs.
ROBOT = robot --catalog catalog-v001.xml

goal: said.txt programs.txt commands.txt

said.txt: in.txt
	echo "say; robot x" 'see (make all)' "a | jq b" | cat > $@
	echo "failed && sed; it's a grep" | tee -a $@ > /dev/null
	printf '%s\n' "one; ../../bin/robot two; ROBOT=../../bin/robot three" | cat >> $@
	echo "$(ROBOT) says no, and so does java -jar robot.jar" | cat >> $@
	for i in $$(cat in.txt); do echo "$$i; comm x"; done | cat >> $@

programs.txt: in.txt
	awk '{ n = $$1; sed = n + 1; print (sed * 2) }' in.txt | cat > $@
	awk '{ grep = $$1; print n; comm = 3; print comm (grep - 1) }' in.txt | cat >> $@
	sed 's/1/a; sed b/' in.txt | grep '; sed' | sed "s/b/(jq c/" >> $@

commands.txt: in.txt
	echo "v: $$(echo 'q; sed r' | sed 's/q/Q/') `echo 's; sed t'; echo u | sed s/u/U/`" | cat > $@
	sh -c 'echo "in; sed x"; cat in.txt | sed s/1/one/' | cat >> $@
	X="a; sed b" sh -c "echo \"\$$X\"; grep 2 in.txt" | cat >> $@
	eval "echo 'x; sed y'; grep 3 in.txt" | cat >> $@
