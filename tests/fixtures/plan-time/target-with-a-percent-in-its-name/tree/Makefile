# Beside a name without a `%`, a name with one is that of a file, and so is one with a
# backslash before its `%`.
all: out.txt %.log both.txt

out.txt %.log: a.txt
	echo "$@ $(patsubst %.log,of %,$@) $(subst %,P,$@) $$(cat $<)" > "$@"

x\%y.csv: b.txt
	cp $< "$@"

both.txt: %.log b.txt | x%y.csv
	cat $^ "$|" > $@

%.csv: a.txt
	echo "by the pattern" > "$@"
