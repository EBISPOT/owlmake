FRESH = true
ifeq ($(FRESH),true)
out.txt: stamp.txt
	echo "fresh from $^" > $@
else
out.txt: kept.txt | cache
	echo "kept from $^" > $@
endif
stamp.txt kept.txt:
	echo $@ > $@
cache:
	mkdir -p $@
	echo made > $@/note.txt
