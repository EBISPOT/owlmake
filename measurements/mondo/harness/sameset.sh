#!/bin/bash
# sameset.sh A B: lines that differ in place / lines that differ once sorted
f(){ case $1 in *.gz) zcat "$1";; *) cat "$1";; esac; }
a=$(diff <(f "$1") <(f "$2") | grep -c '^<'); b=$(diff <(f "$1" | LC_ALL=C sort) <(f "$2" | LC_ALL=C sort) | grep -c '^[<>]'); echo "$a in place, $b once sorted, of $(f "$1" | wc -l)"
