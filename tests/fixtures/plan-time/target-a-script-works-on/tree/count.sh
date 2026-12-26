#!/bin/sh
for f in "$1".t.ofn; do if [ -f "$f" ]; then wc -l < "$f"; else echo none; fi; done >> "$1.count.txt"
