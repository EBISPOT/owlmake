#!/bin/bash
# run.sh REPO SIDE CASE LINE [PREP]
# SIDE: odk | odk2 (the reference again) | om.  Puts an overlay over prist/REPO (prist-om/REPO for om), runs
# PREP in it if one is given, runs LINE by bash in src/ontology of a fresh container, and writes
# results/REPO/CASE.SIDE.{before,after,log,meta}.  What the line writes lands in trees/REPO/CASE.SIDE.up.
set -u
W=/home/user/small-odk; REPO=$1 SIDE=$2 CASE=$3 LINE=$4 PREP=${5:-}
[ $SIDE = om ] && FROM=$W/prist-om/$REPO || FROM=$W/prist/$REPO
T=$W/trees/$REPO/$CASE.$SIDE; R=$W/results/$REPO/$CASE.$SIDE; mkdir -p "$W/results/$REPO"
[ -e "$R.meta" ] && { echo "$R is there already"; exit 0; }
# a run that is put off, or not needed
[ -e "$W/skip/$REPO.$CASE.$SIDE" ] && { echo "$R is skipped"; exit 0; }
# room on the disk is waited for: what is explained is dropped between two looks
while [ $(df --output=avail -m / | tail -1) -lt 5000 ]; do python3 -I $W/bin/slim.py >/dev/null; [ $(df --output=avail -m / | tail -1) -ge 5000 ] && break; echo "$REPO $CASE $SIDE waits for disk" >&2; sleep 60; done
$W/bin/room.sh $$ $REPO $SIDE $CASE
if [ -e "$T" ] || [ -e "$T.up" ]; then umount "$T" 2>/dev/null; rm -rf "$T" "$T.up" "$T.wk"; fi
mkdir -p "$T" "$T.up" "$T.wk" && mount -t overlay overlay -o lowerdir="$FROM",upperdir="$T.up",workdir="$T.wk" "$T" || exit 7
if [ -n "$PREP" ]; then (cd "$T" && bash "$PREP") > "$R.prep" 2>&1; python3 -I $W/bin/snap.py "$T" "$R.before"
else P=$W/results/$REPO/pristine.${SIDE%2}; [ -s "$P" ] || python3 -I $W/bin/snap.py "$FROM" "$P"; ln -sf "pristine.${SIDE%2}" "$R.before"; fi
if [ $SIDE = om ]; then IMG=${OM_IMG:-$(cat $W/prist/$REPO.omimage 2>/dev/null || echo ombare)}; BIN=${OM_BIN:-$W/om/om}; V=(-v "$BIN:/usr/local/bin/om:ro"); sha256sum "$BIN" | cut -c1-12 > "$R.binary"
else IMG=$(cat $W/prist/$REPO.image); V=(); fi
N="so-${REPO//[^a-zA-Z0-9_.-]/_}-$CASE-$SIDE"; docker rm -f "$N" >/dev/null 2>&1
P=http://172.17.0.1:8899
E=(-e http_proxy=$P -e https_proxy=$P -e HTTP_PROXY=$P -e HTTPS_PROXY=$P -e REQUESTS_CA_BUNDLE=/etc/ssl/certs/ca-certificates.crt -e SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt -e GIT_CONFIG_COUNT=1 -e GIT_CONFIG_KEY_0=safe.directory -e "GIT_CONFIG_VALUE_0=*" -e ROBOT_JAVA_ARGS=-Xmx${XMX:-6}G -e JAVA_OPTS=-Xmx${XMX:-6}G)
S=$(date +%s)
CID=$(docker run -d --name "$N" "${E[@]}" ${EXTRA_ENV:-} "${V[@]}" -v "$T:/work" -w "/work/$(cat $W/prist/$REPO.dir)" $IMG bash -c "$LINE") || exit 6
CG=/sys/fs/cgroup/memory/docker/$CID; PEAK=0; LIM=${LIMIT:-7200}
while [ "$(docker inspect -f '{{.State.Running}}' "$N" 2>/dev/null)" = true ]; do
  M=$(awk '$1=="total_rss"||$1=="total_swap"{s+=$2} END{printf "%d",s}' "$CG/memory.stat" 2>/dev/null); M=${M:-0}; [ $M -gt $PEAK ] && PEAK=$M
  [ $(($(date +%s)-S)) -gt $LIM ] && docker kill "$N" >/dev/null
  # `Konclude -h`, which the image runs to print a version, sometimes never ends: a lock of its own
  D=$(($(date +%s)-S)); [ $SIDE != om ] && [ $((D%10)) = 0 ] && docker exec "$N" pkill -O 15 -f '^Konclude -h' 2>/dev/null
  [ $SIDE = om ] && sleep 0.1 || sleep 0.5
done
T1=$(date +%s)
X=$(docker inspect -f '{{.State.ExitCode}}' "$N"); OOM=$(docker inspect -f '{{.State.OOMKilled}}' "$N"); docker logs "$N" > "$R.log" 2>&1; docker rm "$N" >/dev/null
python3 -I $W/bin/snap.py "$T" "$R.after"
umount "$T" && rm -rf "$T" "$T.wk"
echo "exit=$X oom=$OOM seconds=$((T1-S)) peak_gb=$(awk -v p=$PEAK 'BEGIN{printf "%.1f",p/1073741824}') start=$(date -u -d @$S +%FT%TZ) line=$LINE" > "$R.meta"
echo "$REPO $CASE $SIDE $(cat $R.meta)" | tee -a $W/results/all.log
