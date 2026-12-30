#!/bin/bash
# until.sh: compares cases as they finish; ends at the first that does not match, at a memory kill of a measured program, at little disk, or when a queue has nothing left
T=/home/user/mondo/tools; R=/home/user/mondo/runs; k=$(dmesg | grep 'Killed process' | grep -vcE 'rustc|oom_score_adj:900')
left() { while read -r s c; do [ -z "$c" ] || [ -e $R/$c/$s/done ] || echo $c; done < $T/$1.queue | wc -l; }
declare -A was; for q in odk odk2 om om2 om-heavy; do was[$q]=$(left $q); done
python3 -u $T/watch.py > $T/until.out 2>&1 & w=$!
end() { echo "$(date +%T) $1"; cat $T/until.out; kill $w; tail -n 4 $T/compared.log | cut -c1-200; for q in odk odk2 om om2 om-heavy; do echo "$q left $(left $q)"; done; exit 0; }
while sleep 20; do
  [ -s $T/until.out ] && { sleep 5; end "a case does not match"; }
  [ "$(dmesg | grep 'Killed process' | grep -vcE 'rustc|oom_score_adj:900')" != "$k" ] && end "memory kill: $(dmesg | grep 'Killed process' | tail -n 1 | cut -c1-120)"
  [ "$(df --output=avail / | tail -1)" -lt 4000000 ] && end "disk low"
  for q in odk odk2 om om2 om-heavy; do [ ${was[$q]} != 0 ] && [ "$(left $q)" = 0 ] && { sleep 30; end "queue $q is through"; }; done
done
