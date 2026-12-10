plain.md:
	echo "\`\`\`" >> $@

doc.md: q/a.sparql
	echo "# QC" > $@
	for file in q/a.sparql ; do \
		echo "\`\`\`" >> $@ ; \
		cat $${file} >> $@ ; \
		echo "\`\`\`" >> $@ ; \
	done

quoted.txt: q/a.sparql
	sed 's/SELECT/`touch ran-quoted.txt`/' $< > $@
