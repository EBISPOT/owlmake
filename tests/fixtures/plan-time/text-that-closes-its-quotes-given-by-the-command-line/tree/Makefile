# The quotes a variable's text opens with close the ones its line has it in, so a shell reads
# more than a word of it (`a.txt`, `&`, `more=1`). A value without them is one word there.
FILE = "a.txt&more=1"
SAID = "one&two=2"
ADDRESS = "http://127.0.0.1:9/a.tsv?gid=0&single=true"

out.txt: a.txt
	cat "$(FILE)" > $@
	echo "$(SAID)" >> $@
fetched.tsv:
	wget "$(ADDRESS)" -O $@
