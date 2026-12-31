# withguard.sh COMMAND...: runs it with the guard beside it, and again after a while where the guard stopped its compiler
T=/home/user/mondo/scratch; bash $T/guard.sh $$ > $T/guard.out 2>&1 &
export CARGO_INCREMENTAL=0; echo 900 > /proc/self/oom_score_adj
for i in $(seq 1 20); do s=$(grep -c stopped $T/guard.out); nice -n 10 "$@"; e=$?; [ "$(grep -c stopped $T/guard.out)" = "$s" ] && exit $e; sleep 60; done
