FROM ubuntu:24.04
COPY keep-ca.crt /usr/local/share/ca-certificates/keep-ca.crt
COPY requirements.txt /requirements.txt
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates perl python3 python3-pip git >/dev/null && update-ca-certificates && ln -s python3 /usr/bin/python
# what MONDO's own Python scripts import, in the versions the ODK image has
RUN pip install -q --break-system-packages --no-cache-dir -r /requirements.txt
