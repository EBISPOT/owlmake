#!/bin/bash
# scala.sh CMD: in the ODK image, with the two folders Scala CLI keeps its downloads in, which both sides share
docker run --rm --network host -e http_proxy=http://127.0.0.1:8099 -e https_proxy=http://127.0.0.1:8099 -v /home/user/go/coursier:/tools/.coursier-cache -v /home/user/go/cache-home:/root/.cache -v /home/user/go/runs/warm:/w -w /w goodk sh -c "$1"
