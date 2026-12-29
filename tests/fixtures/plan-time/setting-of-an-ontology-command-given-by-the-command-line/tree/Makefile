ROBOT = robot
REPORT_LABEL =
REPORT_FAIL_ON = ERROR
LIMIT ?= 5
FORMAT = $(KIND)
KIND = tsv

out.txt: report.tsv
	cut -f1,2 report.tsv | sort -u > $@

report.tsv: in.ofn
	$(ROBOT) report -i $< $(REPORT_LABEL) --fail-on $(REPORT_FAIL_ON) --base-iri http://x.org/ \
	--limit $(LIMIT) --format $(FORMAT) -o $@
	if [ -f $@ ]; then $(ROBOT) report -i $< --fail-on $(REPORT_FAIL_ON) -o again.tsv; fi
