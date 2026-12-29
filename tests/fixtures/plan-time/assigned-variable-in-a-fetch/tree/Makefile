PLAIN = http://127.0.0.1:9/a.tsv
QUOTED = "http://127.0.0.1:9/b.tsv?gid=0&output=tsv"
INTO = NOFILE
AGENT = curl

out.txt: a.tsv b.tsv c.tsv d.tsv
	cat $^ > $@
a.tsv:
	wget $(PLAIN) -O $@
b.tsv:
	wget $(QUOTED) -O $@
c.tsv:
	wget "$(PLAIN)" -O $@
d.tsv:
	curl -L -H "User-Agent: $(AGENT)" $(PLAIN)/more -o $@
sync:
	wget $(PLAIN) -O $(INTO)
