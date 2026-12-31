#!/bin/sh
# Counts the lines it is given, and has a shell run each with the count in its environment.
echo line >> lines.txt
shift
STAMPED=$(wc -l < lines.txt | tr -d ' ')
export STAMPED
sh -c "$*"
