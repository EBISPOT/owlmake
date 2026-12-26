out.txt: in.txt
	-$(MAKE) half.txt
	$(MAKE) half.txt
	echo "taken for made the second time" > $@
	cat half.txt $< >> $@

half.txt: in.txt
	echo start > $@
	false
