# Both of these end with the blank before the comment, so they are the same text. A run
# that names one of them gives it none, and they are not.
ONE = same # note
OTHER = same # note
out.txt:
	if [ "$(subst x,y,$(ONE))" = "$(subst x,y,$(OTHER))" ]; then echo same > $@; else echo differ > $@; fi
