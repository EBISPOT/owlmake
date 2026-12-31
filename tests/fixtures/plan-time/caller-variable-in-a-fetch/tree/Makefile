U ?= http://127.0.0.1:9
URL ?= http://127.0.0.1:9/c.txt
KIND ?= text/plain

out.txt: a.txt b.txt c.txt
	cat $^ > $@
a.txt:
	wget $(U)/a.txt -O $@
b.txt:
	curl -sL -H "Accept: $(KIND)" $(U)/b.txt | sort > $@
c.txt:
	wget $(URL)
