#!/usr/bin/env bash
# Write tests/fixtures/gzip: data of several kinds, each as a `.gz` file, and answers.tsv,
# which holds the length and the SHA-1 of what GNU gzip makes of each at each level.
#
#   scripts/gen_gzip_fixture.sh [IMAGE]
#
# IMAGE is the ODK image whose gzip is asked (obolibrary/odkfull:v1.7 when none is given).
set -euo pipefail
image=${1:-obolibrary/odkfull:v1.7}
cd "$(dirname "$0")/.."
folder=tests/fixtures/gzip
rm -rf "$folder"
mkdir -p "$folder"
python3 - "$folder" <<'PYTHON'
import random, sys
folder = sys.argv[1]
r = random.Random(3)
names = [bytes(r.choices(b"abcdefghijklmnopqrstuvwxyz", k=r.randint(2, 9))) for _ in range(300)]

def noise(n): return r.randbytes(n)
def words(n):
    text = bytearray()
    while len(text) < n:
        text += r.choice(names) + b" "
    return bytes(text[:n])
def steep(n):
    """Bytes of which each is written half as often as the one before."""
    return bytes(min(40, int(r.expovariate(0.7))) for _ in range(n))
def again(n, period):
    return (noise(period) * (n // period + 1))[:n]
def copies(n):
    """Runs from everywhere in the window and a little beyond it, among noise."""
    text = bytearray(noise(50))
    while len(text) < n:
        if r.random() < 0.3:
            text += noise(r.randint(1, 20))
        else:
            back = r.randint(1, min(len(text), r.choice([4096, 4100, 32506, 32600])))
            start = len(text) - back
            text += text[start:start + r.randint(3, r.choice([4, 20, 300]))]
    return bytes(text[:n])
def near(distances):
    """Three bytes copied from each distance, among bytes of seven bits."""
    text = bytearray(r.choices(range(128), k=5000))
    for back in distances:
        text += text[-back:len(text) - back + 3] + bytes(r.choices(range(128), k=7))
    return bytes(text)
def gaps(*between):
    """Bytes of an alphabet with that many bytes missing between each two."""
    letters = [0]
    for gap in between:
        letters.append(letters[-1] + gap + 1)
    return bytes(r.choices(letters, k=4000))

data = {
    "nothing": b"",
    "one-byte": b"a",
    "short": b"a set of names, a set of terms, a set of names",
    # As long in codes of its own as in the fixed ones.
    "codes-alike": b":I$=BC)',:$%:C9()0DB(<G;!!:@,&.G)K@6HGA$$G$0.H&C810<457;&FI84>H,",
    # As long in the fixed codes as it is unpacked.
    "as-it-is": bytes([
        27, 34, 3, 127, 155, 134, 165, 0, 104, 53, 176, 44, 6, 90, 80, 158, 0, 50, 111, 28, 163, 18, 194, 32, 39, 93,
        128, 195, 81, 6, 191, 26, 151, 43, 85, 6, 50, 21, 195, 188, 70, 193, 133, 15, 161, 14, 6, 39, 169, 135, 85, 57,
        133, 107, 41, 148, 104]),
    "one-byte-again": bytes(70000),
    "noise": noise(40000),
    "words": words(150000),
    "steep": steep(60000),
    "window": again(66000, 32506) + again(1000, 257),
    # It ends where the window has no room for a whole run and has not moved on.
    "window-end": words(65400),
    "copies": copies(200000),
    "near": near(range(4090, 4102)),
    "gaps": gaps(1, 2, 3, 4, 9, 10, 11, 12, 137) + gaps(138, 5, 6, 7) + gaps(139, 20, 1),
    "mixed": b"".join(kind(r.randint(1, 9000)) for _ in range(5) for kind in (noise, words, steep, bytes, copies)),
}
for name, of in data.items():
    open(f"{folder}/{name}", "wb").write(of)
PYTHON
docker run --rm -v "$PWD/$folder:/data" -w /data "$image" bash -c '
  gzip --version | sed -n "1s/^/# /p"
  for file in *; do
    for level in 1 2 3 4 5 6 7 8 9; do
      gzip -n -$level -c $file > /tmp/packed
      printf "%s\t%s\t%s\t%s\n" $file $level $(stat -c %s /tmp/packed) $(sha1sum /tmp/packed | cut -d" " -f1)
    done
  done' > /tmp/answers.$$
gzip -n -9 "$folder"/*
mv /tmp/answers.$$ "$folder/answers.tsv"
