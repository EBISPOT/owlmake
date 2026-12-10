TAG := $(shell head -1 tag.txt)
URL := http://127.0.0.1:9/releases/$(TAG)/x.owl

x.owl:
	wget $(URL) -O $@
