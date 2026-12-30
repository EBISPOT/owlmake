FROM ubuntu:24.04
COPY replay.crt /usr/local/share/ca-certificates/replay.crt
RUN mkdir -p /etc/ssl/certs && cp /usr/local/share/ca-certificates/replay.crt /etc/ssl/certs/ca-certificates.crt
