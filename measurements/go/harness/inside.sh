#!/bin/bash
# runs one line in the container: /out/N.{log,exit,secs,mem}; mem is the peak of the memory held by all its processes (rss, no page cache)
n=$1; line=$2
( m=0; while :; do read -r a < <(sed -n 's/^anon //p; s/^total_rss //p' /sys/fs/cgroup/memory.stat /sys/fs/cgroup/memory/memory.stat 2>/dev/null); [ "$a" -gt "$m" ] && { m=$a; echo $m > /out/$n.mem; }; sleep 0.5; done ) & s=$!
cd /work; t=$(date +%s.%N)
sh -e -c "$line" > /out/$n.log 2>&1; e=$?
echo $e > /out/$n.exit; awk -v a=$t -v b=$(date +%s.%N) 'BEGIN{printf "%.0f\n", b-a}' > /out/$n.secs
kill $s 2>/dev/null; exit 0
