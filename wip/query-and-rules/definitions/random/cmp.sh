# cmp.sh BIN TAG : ofn output and the statements reported unread, against ROBOT
s=0; w=""; m=0; mm=""
for i in d*.owl; do k=${i%.owl}; cmp -s $k.r1.ofn $k.r2.ofn || continue; rm -f $k.$2.ofn; $1 convert -i $i -f ofn -o $k.$2.ofn </dev/null >$k.$2.log 2>&1; if [ -s $k.$2.ofn ] && cmp -s $k.r1.ofn $k.$2.ofn; then s=$((s+1)); else w="$w $k:$(diff $k.r1.ofn $k.$2.ofn 2>&1 | grep -c '^[<>]')"; fi
diff <(grep '^ - ' $k.rlog1 | sort) <(grep '^ - ' $k.$2.log | sort) >/dev/null && m=$((m+1)) || mm="$mm $k"; done
echo "$2 same $s differ $(echo $w | wc -w):" $w | cut -c1-400; echo "messages same $m other:" $mm | cut -c1-300
