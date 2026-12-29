# Jars the repository has rules of its own for: a tool of its own, and a plugin it has ROBOT
# load. `odk.jar` is one the standard build installs from its image.
.PHONY: custom_robot_plugins
custom_robot_plugins: $(ROBOT_PLUGINS_DIRECTORY)/own.jar

$(ROBOT_PLUGINS_DIRECTORY)/own.jar:
	mkdir -p $(@D); echo own > $@

tools/%.jar: tools/%.txt
	cp $< $@

jars.txt: tools/x.jar | $(ROBOT_PLUGINS_DIRECTORY)/own.jar $(ROBOT_PLUGINS_DIRECTORY)/odk.jar all_robot_plugins
	cat $^ $(ROBOT_PLUGINS_DIRECTORY)/own.jar > $@

wanting.txt: gone.jar
	cp $< $@

# The download of a mirror, by the name either release gives it, which waits for the plugins.
.PHONY: mirror-ro download-mirror-ro
mirror-ro download-mirror-ro: | $(TMPDIR) all_robot_plugins $(ROBOT_PLUGINS_DIRECTORY)/odk.jar
	cp tools/ro.owl $(TMPDIR)/$@.owl

$(MIRRORDIR)/ro.owl: | all_robot_plugins $(ROBOT_PLUGINS_DIRECTORY)/odk.jar
