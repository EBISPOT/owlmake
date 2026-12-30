FROM ubuntu:24.04
COPY ca.crt /usr/local/share/ca-certificates/measure.crt
ARG http_proxy
ARG https_proxy
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates perl python3 python3-yaml git libwww-perl time procps >/dev/null && update-ca-certificates
RUN ! which java make robot sssom-cli odk-helper runoak owltools fastobo-validator
