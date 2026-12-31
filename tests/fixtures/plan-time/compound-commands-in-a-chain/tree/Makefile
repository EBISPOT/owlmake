out.txt: q/a.sparql
	echo "# QC" > $@ &&\
	for file in q/*.sparql ; do \
		echo "### " $$(basename $${file}) >> $@ ; \
		cat $${file} >> $@ ; \
	done &&\
	echo "end" >> $@
	echo "## if" >> $@ && if [ -s q/b.sparql ] ; then echo "b: some" >> $@ ; else echo "b: none" >> $@ ; fi && echo "after if" >> $@
	echo "## case" >> $@ && case "$@" in *.txt) echo "text" >> $@ ;; *) echo "other" >> $@ ;; esac && echo "after case" >> $@
	echo "## nested" >> $@ && for a in 1 2 ; do for b in x y ; do echo "$$a$$b" >> $@ ; done ; done && echo "after nested" >> $@
	echo "## while" >> $@ && while [ ! -f q/a.sparql ] ; do echo "never" >> $@ ; done && echo "after while" >> $@
