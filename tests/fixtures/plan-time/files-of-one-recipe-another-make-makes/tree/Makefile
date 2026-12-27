# Files one recipe makes at once, by starting another make: made where one of them is not
# there, and left as they are where all are.

out.txt: left.txt right.txt here.txt there.txt
	cat $^ > $@

left.txt right.txt &:
	$(MAKE) both

here.txt there.txt &:
	$(MAKE) again

.PHONY: both again
both:
	echo "new left" > left.txt
	echo "new right" > right.txt
again:
	echo again > here.txt
	echo again > there.txt
