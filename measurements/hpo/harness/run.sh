#!/bin/bash
# run.sh SIDE TREE TAG LINE [IMAGE]   SIDE: odk | om.  Runs LINE in TREE/src/ontology; keeps status, time, memory and every file written.
set -u
SIDE=$1 TREE=$(realpath "$2") TAG=$3 LINE=$4 M=/home/user/measure
OUT=$M/out/$TAG; mkdir -p "$OUT"; rm -f "$OUT"/{status,manifest}
[ $SIDE = odk ] && IMG=${5:-odk-replay:v1.6} || IMG=${5:-om-bare}
P=http://172.17.0.1:3128
N=m_${TAG//[^a-zA-Z0-9_]/_}
docker rm -f $N >/dev/null 2>&1
[ -n "${KEEP:-}" ] && [ -f "$OUT/stamp" ] || { sleep 0.05; touch "$OUT/stamp"; sleep 0.05; }
T0=$(date +%s.%N)
docker run -d --name $N -v "$TREE":/work -v $M/${OMBIN:-bin}:/opt/om:ro -w /work/src/ontology ${ENVS:-} \
  -e http_proxy=$P -e https_proxy=$P -e HTTP_PROXY=$P -e HTTPS_PROXY=$P -e no_proxy= \
  -e SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
  -e GIT_CONFIG_COUNT=1 -e GIT_CONFIG_KEY_0=safe.directory -e GIT_CONFIG_VALUE_0='*' \
  $IMG bash -c "export PATH=\$PATH:/opt/om; $LINE" >/dev/null || exit 1
ID=$(docker inspect -f '{{.Id}}' $N); PEAK=0
CG=/sys/fs/cgroup/memory/docker/$ID
while [ "$(docker inspect -f '{{.State.Running}}' $N)" = true ]; do
  A=$(awk '$1=="total_rss"{print $2;exit}' "$CG/memory.stat" 2>/dev/null); [ -n "${A:-}" ] && [ "$A" -gt $PEAK ] && PEAK=$A
  sleep 0.3
done
T1=$(date +%s.%N)
ST=$(docker inspect -f '{{.State.ExitCode}} oom={{.State.OOMKilled}}' $N)
docker logs $N > "$OUT/log" 2>&1; docker rm $N >/dev/null
echo "status=$ST secs=$(echo "$T1 $T0" | awk '{printf "%.0f",$1-$2}') peakMB=$((PEAK/1048576))  line=$LINE" | tee "$OUT/status"
( cd "$TREE" && find . -path ./.git -prune -o -type f -newer "$OUT/stamp" -print | sed 's|^\./||' | sort > "$OUT/written"
  git -c safe.directory='*' -c core.quotepath=off ls-files -d > "$OUT/deleted"
  tr '\n' '\0' < "$OUT/written" | xargs -0 -r sha256sum | awk '{h=$1; sub(/^[^ ]+ +/,""); print h"\t"$0}' > "$OUT/manifest"
  tr '\n' '\0' < "$OUT/written" | xargs -0 -r stat -c '%s	%n' > "$OUT/sizes"
  rm -rf "$OUT/files"; mkdir -p "$OUT/files"; tr "\n" "\0" < "$OUT/written" | tar cf - --null -T - | tar xf - -C "$OUT/files" )
wc -l < "$OUT/written"
