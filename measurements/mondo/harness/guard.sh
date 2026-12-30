# guard.sh PID: stops the compiler that PID started when programs wait for memory more than a quarter of the last 10 s, or less than 700 MB is left, twice running
n=0
while sleep 4; do
  kill -0 $1 2>/dev/null || { echo "$(date +%T) through"; exit; }
  f=$(awk '/full/{split($2,a,"=");print int(a[2])}' /proc/pressure/memory); m=$(awk '/MemAvailable/{print int($2/1024)}' /proc/meminfo)
  [ "$f" -ge 25 ] || [ "$m" -lt 700 ] && n=$((n+1)) || n=0
  [ $n -ge 2 ] && pgrep -x rustc > /dev/null && { echo "$(date +%T) full $f, $m MB left: compiler stopped"; pkill -9 -x rustc; n=0; }
done
