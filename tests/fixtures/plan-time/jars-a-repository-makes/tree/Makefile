# Jars like any other file: one a rule makes, one a pattern rule makes, and one that is there.
out.txt: tools/x.jar lib/there.jar | lib/y.jar tools/plugins/z.jar
	cat $^ lib/y.jar tools/plugins/z.jar > $@

tools/x.jar:
	mkdir -p tools; echo x > $@

lib/%.jar: lib/%.txt
	cp $< $@

# A folder of this name is no other than the rest where nothing loads plugins from it.
tools/plugins/z.jar: | tools/plugins
	echo z > $@

tools/plugins:
	mkdir -p $@

.PRECIOUS: lib/%.jar
