FROM ubuntu:24.04
# what runs the repository's own programs, and nothing else: Perl for ../util/*.pl, Souffle (with its preprocessor) for
# ../util/*.dl, Scala CLI with a JRE for ../util/*.sc
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates ca-certificates-java perl openjdk-11-jre-headless mcpp unzip libffi8 libgomp1 libncurses6 libsqlite3-0 zlib1g >/dev/null
COPY --from=obolibrary/odkfull:v1.6.1 /usr/local/bin/souffle /usr/local/bin/souffle
COPY --from=obolibrary/odkfull:v1.6.1 /usr/local/include/souffle /usr/local/include/souffle
COPY --from=obolibrary/odkfull:v1.6.1 /tools/scala-cli /tools/scala-cli.jar /tools/
RUN ln -s /tools/scala-cli /usr/local/bin/scala-cli
ENV COURSIER_CACHE=/tools/.coursier-cache
COPY keep-ca.crt /usr/local/share/ca-certificates/keep-ca.crt
RUN update-ca-certificates >/dev/null 2>&1; \
    keytool -importcert -noprompt -alias keep -file /usr/local/share/ca-certificates/keep-ca.crt -keystore /etc/ssl/certs/java/cacerts -storepass changeit 2>/dev/null || true; \
    N=$(dirname $(dirname $(readlink -f $(which java))))/conf/net.properties; \
    printf 'http.proxyHost=127.0.0.1\nhttp.proxyPort=8099\nhttps.proxyHost=127.0.0.1\nhttps.proxyPort=8099\n' >> $N
