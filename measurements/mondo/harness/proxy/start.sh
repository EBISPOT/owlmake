#!/bin/sh
# starts the keeping proxy on 0.0.0.0:8099 if it does not run
curl -s -o /dev/null -m 3 http://127.0.0.1:8099/ && { echo running; exit 0; }
cd /home/user/mondo/scratch/proxy
KEEP_VIA_PORT=$(echo $HTTPS_PROXY | sed "s/.*://; s#/##") KEEP_DIR=/home/user/mondo/scratch/proxy/cache setsid nohup env -u HTTPS_PROXY -u https_proxy /home/user/mondo/scratch/mpenv/bin/mitmdump -q --listen-host 0.0.0.0 -p 8099 -s keep.py --set confdir=/home/user/mondo/scratch/proxy/conf --set connection_strategy=lazy --set upstream_cert=false --set ssl_verify_upstream_trusted_ca=$CA_BUNDLE --set flow_detail=0 --set http2=false > /home/user/mondo/scratch/proxy/out.log 2>&1 &
