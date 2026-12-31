#!/bin/bash
# lane.sh SIDES CASE... : each case on each side, one after another; SIDES by commas
sides=${1//,/ }; shift; cd /home/user/go; for c in "$@"; do for s in $sides; do bash tools/job.sh $s $c; echo "$(date +%T) $c $s exit $(cat runs/$c/$s/out/*.exit | tr '\n' ' ')" >> runs/lanes.log; done; done
