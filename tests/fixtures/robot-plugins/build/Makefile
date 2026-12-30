ROBOT = robot --catalog catalog-v001.xml
O = http://purl.obolibrary.org/obo/ex

.PHONY: all check
all: patched.ofn patched.obo both.ofn imports.ofn replaced.owl joined.owl new.ofn changes.out.kgcl changes.out.yaml rejects.rej minted.ofn kept.ofn drawn.ofn check

patched.ofn: terms.ofn patch.kgcl
	$(ROBOT) kgcl:apply -i $< -K patch.kgcl annotate --annotation rdfs:comment again -o $@

patched.obo: terms.obo
	$(ROBOT) kgcl:apply -i $< --add-prefixes context.json -k "rename EX:0000003 from 'kidney' to 'nephros'" convert --format obo --check false -o $@

both.ofn: terms.ofn patch.kgcl
	$(ROBOT) kgcl:apply -i $< -K patch.kgcl -o first.ofn odk:obsolete-replace --obsolete obo:EX_0000009 --replacement obo:EX_0000010 -o $@

imports.ofn: importing.ofn
	$(ROBOT) odk:import -i $< --exclusive true --add $(O)/second.owl convert -f ofn -o $@

replaced.owl: nested.owl
	$(ROBOT) odk:obsolete-replace -i $< --obsolete obo:EX_0000002 --replacement obo:EX_0000001 -o $@

joined.owl: joined.ofn
	$(ROBOT) odk:obsolete-replace -i $< --obsolete obo:EX_0000002 --replacement obo:EX_0000001 convert -o $@

new.ofn:
	$(ROBOT) kgcl:apply --create -k "create class <http://example.org/liver> 'liver'" -o $@

changes.out.kgcl: pending.ofn
	$(ROBOT) kgcl:extract -i $< -K $@ --older-than 1

changes.out.yaml: pending.ofn
	$(ROBOT) kgcl:extract -i $< -Y $@

rejects.rej: terms.ofn rejected.kgcl
	$(ROBOT) kgcl:apply -i $< -K rejected.kgcl --reject-file $@

minted.ofn: temporary.ofn
	$(ROBOT) kgcl:mint -i $< --minted-id-prefix http://purl.obolibrary.org/obo/EX_ --min-id 70 --max-id 99 --pad-width 4 -o $@

kept.ofn: temporary.ofn minter-ranges.owl
	$(ROBOT) kgcl:mint -i $< --id-range-file minter-ranges.owl --minted-from-property http://purl.obolibrary.org/obo/IAO_0000233 \
		--keep-deprecated convert -f ofn -o $@

drawn.ofn: temporary.ofn
	$(ROBOT) kgcl:mint -i $< --id-range-name One -o $@

check: terms.ofn
	$(ROBOT) odk:check -i $< --checks deprecated-references
