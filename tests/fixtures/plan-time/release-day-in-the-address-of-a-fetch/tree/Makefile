TODAY ?= $(shell date +%Y-%m-%d)
TAGNAME = v$(TODAY)

tag.json:
	curl -s http://127.0.0.1:9/releases/tags/$(TAGNAME) > $@
posted.json:
	curl -s -X POST -d '{ "tag_name": "$(TAGNAME)" }' http://127.0.0.1:9/releases > $@
