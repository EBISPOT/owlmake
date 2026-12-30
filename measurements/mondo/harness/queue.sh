#!/bin/bash
# queue.sh NAME: runs the "SIDE CASE" lines of tools/NAME.queue one after another; lines may be added while it runs.
# A job that was cut off has no "done" and is run again from a clean tree.
T=/home/user/mondo/tools; q=$T/$1.queue
while :; do
  j=$(while read -r s c; do [ -n "$c" ] && [ ! -e /home/user/mondo/runs/$c/$s/done ] && { echo $s $c; break; }; done < $q)
  [ -z "$j" ] && { sleep 5; [ -e $T/$1.stop ] && exit; continue; }
  echo "$(date +%T) start $j" >> $T/$1.log; bash $T/job.sh $j; echo "$(date +%T) end $j" >> $T/$1.log
done
