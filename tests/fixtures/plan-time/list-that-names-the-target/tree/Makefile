FILES =
.PHONY: all.txt
all.txt: $(FILES)
	cat $^ > all.new
	mv all.new $@
	echo "$^" >> $@
