#!/bin/sh
set -e
# The release has every part and leaves the bridges as they are.
sh run.sh make out.txt PARTS="a.txt b.txt" BRI=false
