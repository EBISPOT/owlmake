SHARED_COMMANDS =

out.owl: in.owl extra.owl
	robot merge -i $< \
		$(SHARED_COMMANDS) \
		annotate --ontology-iri http://example.org/out.owl --output $@
