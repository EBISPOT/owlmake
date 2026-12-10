tmp/n.txt: x.txt
	mkdir -p tmp && cat x.txt > $@

out.txt: tmp/n.txt
	echo "$(shell head -1 tmp/n.txt)" > $@
