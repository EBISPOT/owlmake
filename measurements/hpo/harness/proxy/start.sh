#!/bin/bash
cd /home/user/measure/proxy; mkdir -p cache conf
export REPLAY_CACHE=$PWD/cache REPLAY_LOG=$PWD/requests.log
exec ../venv/bin/mitmdump -q --set confdir=$PWD/conf --mode upstream:$(echo "$HTTPS_PROXY" | grep -oE "http://[^/]*") --listen-host 0.0.0.0 --listen-port 3128 \
  --set ssl_verify_upstream_trusted_ca=/root/.ccr/ca-bundle.crt --set block_global=false -s replay.py
