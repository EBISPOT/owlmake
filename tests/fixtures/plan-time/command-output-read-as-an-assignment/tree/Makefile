# What a command prints is read as the text of the assignment it stands in: a `\#` is a
# `#`, a `#` opens a comment, a `$$` is a `$`, and the blanks it opens with go.

.PHONY: goals
goals: on-one-line.txt with-commas.txt message.txt hash.txt comment.txt backslashes.txt blanks.txt \
  beside-text.txt behind-text.txt when-read.txt added.txt in-double-quotes.txt dollar.txt lines.txt path.txt

query.rq: names.txt
	printf 'PREFIX x: <http://example.org/x#>\nSELECT * WHERE { ?s ?p "%s" . }\n' "$$(cat $<)" > $@

# A file the build makes is read when the recipe that reads it runs.
on-one-line.txt: query.rq
	$(eval QUERY := $(shell tr '\n' ' ' < $< | sed 's/\#/\\#/g'))
	printf '[%s]\n' '$(QUERY)' > $@

with-commas.txt: query.rq
	$(eval QUERY := $(shell tr '\n' ',' < $< | sed 's/\#/\\#/g'))
	printf '[%s]\n' '$(QUERY)' > $@

message.txt: query.rq
	$(eval QUERY := $(shell tr '\n' ' ' < $< | sed 's/\#/\\#/g'))
	echo '$(QUERY)' > $@

hash.txt:
	$(eval X := $(shell cat hash.in))
	echo '[$(X)]' > $@

comment.txt:
	$(eval X := $(shell cat comment.in))
	echo '[$(X)]' > $@

backslashes.txt:
	$(eval X := $(shell cat backslashes.in))
	printf '[%s]\n' '$(X)' > $@

blanks.txt:
	$(eval X := $(shell cat blanks.in))
	echo '[$(X)]' > $@

beside-text.txt:
	$(eval X := see $(shell cat hash.in) there)
	echo '[$(X)]' > $@

# Behind other text the blanks stay, and a comment takes what follows it alone.
behind-text.txt:
	$(eval X := see$(shell cat blanks.in))
	$(eval Y := see $(shell cat comment.in))
	$(eval Z := $(shell cat blanks.in)there)
	echo '[$(X)] [$(Y)] [$(Z)]' > $@

when-read.txt:
	$(eval X = $(shell cat hash.in))
	echo '[$(X)]' > $@

added.txt:
	$(eval X += $(shell cat hash.in))
	echo '[$(X)]' > $@

in-double-quotes.txt:
	$(eval X := $(shell cat words.in))
	echo "[$(X)]" > $@

dollar.txt:
	$(eval X := $(shell cat dollar.in))
	echo '[$(X)]' > $@

lines.txt:
	$(eval X := $(shell cat lines.in))
	echo '[$(X)]' > $@

path.txt:
	$(eval X := $(shell cat path.in))
	cp $(X) $@
