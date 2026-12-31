#!/bin/sh
# Writes down the lines it is given, and has a shell run each with their number in its environment.
printf '%s\n' "$*" >> lines.txt
shift
STAMPED=$(wc -l < lines.txt | tr -d ' ')
export STAMPED
sh -c "$*"
