BRI = true

out.txt: bridge/map.txt reports/map.txt
	cat bridge/map.txt reports/map.txt > $@

ifeq ($(BRI),true)
bridge/map.txt: data.txt
	cp $< $@
endif

reports/map.txt: data.txt
	mkdir -p reports && cp $< $@
