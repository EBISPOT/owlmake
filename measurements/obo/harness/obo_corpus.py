#!/usr/bin/env python3
"""Measure what `om` writes in OBO over a corpus of released ontologies and edit files (corpus.tsv).

  obo_corpus.py fetch DIR                       download the corpus into DIR (about 1.1 GB)
  obo_corpus.py run DIR NEW [--base BASE]       the three counts of ../../obo.md, by the binary NEW against BASE
  obo_corpus.py read-back OM ONTOLOGY FILE.obo  what reading FILE.obo back loses of ONTOLOGY, and what it adds

`run` takes --jobs N, --only NAME,NAME… and --out DIR, which keeps every file NEW wrote with nothing emulated.
"""
import argparse, concurrent.futures, csv, hashlib, os, re, subprocess, sys, tempfile, urllib.request
from collections import Counter
from pathlib import Path

LIST = Path(__file__).with_name('corpus.tsv')
RELEASES = {'1.5': ('1.9.7', '1.5.4'), '1.6': ('1.9.8', '1.6.0'), '1.6.1': ('1.9.10', '1.6.1'), '1.7': ('1.9.11', '1.7.0')}


def corpus(only=None):
    rows = list(csv.DictReader(open(LIST), delimiter='\t'))
    return [row for row in rows if not only or row['file'] in only]


def fetch(folder):
    """A release may have moved on since the list was made: that is said, and the file is kept."""
    def one(row):
        path = folder / row['file']
        if not path.exists():
            asked = urllib.request.Request(row['url'], headers={'User-Agent': 'obo-corpus'})
            data = urllib.request.urlopen(asked, timeout=600).read()
            if row['imports'] == 'taken out':
                line = b'import: ' if path.suffix == '.obo' else b'Import('
                data = b''.join(l for l in data.splitlines(True) if not l.startswith(line))
            path.write_bytes(data)
        same = hashlib.sha256(path.read_bytes()).hexdigest() == row['sha256']
        return f"{row['file']}: {'as listed' if same else 'another version than the list has'}"
    folder.mkdir(parents=True, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for done in [pool.submit(one, row) for row in corpus()]:
            try:
                print(done.result(), flush=True)
            except Exception as error:
                print(f'not fetched: {error}', flush=True)


def convert(om, source, to, release=None):
    robot, odk = RELEASES.get(release, (None, None))
    emulated = [f'__emulate-robot-version={robot}', f'__emulate-odk-version={odk}'] if release else []
    run = subprocess.run([om, *emulated, 'convert', '-i', source.name, '--check', 'false', '-o', str(to)],
                         cwd=source.parent, capture_output=True, text=True)
    return run.returncode == 0


def digest(om, source, release):
    """The bytes `om` writes of `source` under `release`, or None where it refuses it."""
    with tempfile.TemporaryDirectory(dir=source.parent) as folder:
        to = Path(folder) / 'x.obo'
        return hashlib.sha256(to.read_bytes()).hexdigest() if convert(om, source, to, release) else None


# Reading back: the differences `om diff` finds are compared as trees, with annotations in no order and a
# text typed as a string or not.
OIO, OBO = 'http://www.geneontology.org/formats/oboInOwl#', 'http://purl.obolibrary.org/obo/'
TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"(?:@[\w-]+|\^\^(?:<[^>]*>|[\w:.-]+))?|<[^>]*>(?:\[[^\]]*\])?|[()]|[^\s()"<>]+', re.S)
UNORDERED = {'ObjectIntersectionOf', 'ObjectUnionOf', 'EquivalentClasses', 'DisjointClasses', 'ObjectOneOf', 'DisjointUnion'}


def tree(axiom):
    stack = [[]]
    for token in TOKEN.findall(axiom.rstrip()):
        if token == '(':
            stack.append([stack[-1].pop()])
        elif token == ')':
            done = stack.pop()
            stack[-1].append(done)
        else:
            token = token.removesuffix('^^xsd:string')
            stack[-1].append('_:x' if token.startswith('_:genid') else token)
    return stack[0][0] if stack[0] else axiom


def canonical(part):
    if isinstance(part, str):
        return part
    inside = [canonical(p) for p in part[1:]]
    notes = sorted(p for p in inside if p.startswith('Annotation('))
    rest = [p for p in inside if not p.startswith('Annotation(')]
    if part[0] in ('ObjectIntersectionOf', 'ObjectUnionOf') and len(rest) == 1:
        return rest[0]  # OWL 2 reads a list of one class as that class
    return part[0] + '(' + ' '.join(notes + (sorted(rest) if part[0] in UNORDERED else rest)) + ')'


def read_back(om, ontology, obo):
    """What is lost and what is made up, but for what reading any OBO file states of its own accord (the id
    and the header's namespace of a frame, the format version, the labels of the format's own properties, the
    merged term an `alt_id:` names) and for `X below (A and B)` against its two parts. A declaration counts
    where neither a declaration nor a statement read back names the entity."""
    said = subprocess.run([om, 'diff', '--left', str(ontology), '--right', str(obo)], capture_output=True, text=True)
    sides, side = {'left': [], 'right': []}, None
    for line in said.stdout.split('\n'):
        heading = re.match(r'\d+ axioms? in (left|right) ontology but not in', line)
        if heading:
            side = sides[heading[1]]
        elif side is not None and re.match(r'[-+] ', line):
            side.append(line[2:])
        elif side:
            side[-1] += '\n' + line
    if not sides['left'] and not sides['right'] and 'identical' not in said.stdout:
        return None
    text = obo.read_text(errors='replace')
    first = lambda tag: (re.findall(rf'^{tag}: (.*)$', text, re.M) or [None])[0]
    spaces = dict(re.findall(r'^idspace: (\S+) (\S+)', text, re.M))
    namespace, own = first('default-namespace'), OBO + (first('ontology') or 'TEMP') + '#'

    def address(name):
        prefix, colon, local = name.partition(':')
        if name.startswith('http'):
            return name
        return own + name if not colon else spaces.get(prefix, OBO + prefix + '_') + local
    merged = {address(name) for name in re.findall(r'^alt_id: (\S+)', text, re.M)}

    def by_the_reader(axiom):
        if axiom.startswith(('Declaration(', 'OntologyID(Anonymous')) or 'hasOBOFormatVersion>' in axiom:
            return True
        tag = re.match(rf'AnnotationAssertion\(<{OIO}(\w+)> ', axiom)
        if tag and (tag[1] in ('id', 'shorthand', 'hasAlternativeId')
                    or tag[1] == 'hasOBONamespace' and namespace and f'"{namespace.strip()}"' in axiom):
            return True
        if re.match(rf'AnnotationAssertion\(rdfs:label <({OIO}|{OBO}IAO_0(000115|000424|000425|000427|100001)>)', axiom):
            return True
        of_merged = re.match(rf'AnnotationAssertion\((?:owl:deprecated|<{OBO}IAO_(?:0100001|0000231)>) <([^>]*)>', axiom)
        return bool(of_merged) and of_merged[1].replace('_#', '_') in merged

    left, right = (Counter(canonical(tree(axiom)) for axiom in sides[side]) for side in ('left', 'right'))
    both = left & right
    left, right = left - both, right - both
    added = {axiom for axiom in right if not by_the_reader(axiom)}
    names = set()
    if left:
        with tempfile.TemporaryDirectory() as folder:
            to = Path(folder) / 'x.ofn'
            subprocess.run([om, 'convert', '-i', str(obo), '-o', str(to)], capture_output=True)
            again = to.read_text(errors='replace') if to.exists() else ''
        prefixes = dict(re.findall(r'^Prefix\((\S*?:)=<([^>]*)>\)', again, re.M))
        body = re.sub(r'"(?:[^"\\]|\\.)*"', '""', '\n'.join(l for l in again.split('\n') if not l.startswith(('#', 'Prefix('))))
        names = set(re.findall(r'<([^>]*)>', body))
        names |= {prefixes[p] + local for p, local in re.findall(r'(?<![\w.<-])([\w.-]+:)([\w.-]+)', body) if p in prefixes}
        names |= {short for short in re.findall(r'(?<![\w.<-])[\w.-]+:[\w.-]+', body)}
    lost, undeclared = [], []
    for axiom in left:
        entity = re.match(r'Declaration\(\w+\(<?(.*?)>?\)\)$', axiom)
        if entity:
            if entity[1] not in names and not re.match(r'(owl|rdfs?|xsd):', entity[1]):
                undeclared.append(axiom)
            continue
        parts = tree(axiom)
        if parts[0] == 'SubClassOf' and isinstance(parts[-1], list) and parts[-1][0] == 'ObjectIntersectionOf':
            of_it = {canonical(parts[:-1] + [part]) for part in parts[-1][1:]}
            if all(part in right or part in both or part in again for part in of_it):
                added -= of_it
                continue
        lost.append(axiom)
    return lost, sorted(added), undeclared


def changed(old, new):
    """How many lines of `new` are not in `old`, and of `old` not in `new`. One that moved is in both."""
    lines = [Counter(path.read_bytes().split(b'\n')) for path in (old, new)]
    return (lines[1] - lines[0]).total(), (lines[0] - lines[1]).total()


def measure(row, folder, new, base, out):
    source, name = folder / row['file'], row['file']
    result = {'file': name}
    for release in RELEASES if base else ():
        was, now = digest(base, source, release), digest(new, source, release)
        result[f'odk-{release}'] = 'refused by both' if was is now is None else 'same' if was == now else 'DIFFERENT'
    written = out / f'{name}.obo'
    if not convert(new, source, written):
        return {**result, 'default': 'refused'}
    result['default'] = written.stat().st_size
    if base:
        with tempfile.TemporaryDirectory(dir=folder) as other:
            before = Path(other) / 'x.obo'
            result['new lines'], result['gone lines'] = changed(before, written) if convert(base, source, before) else ('', '')
    back = read_back(new, source, written)
    kinds = ('lost', 'made up', 'undeclared')
    return {**result, **(dict(zip(kinds, map(len, back))) if back else dict.fromkeys(kinds, 'cannot be read'))}


def run(options):
    folder, new = Path(options.dir).resolve(), os.path.abspath(options.new)
    base = options.base and os.path.abspath(options.base)
    kept = Path(options.out).resolve() if options.out else None
    page = subprocess.run([new, '__emulation-page'], capture_output=True).stdout
    print(f'# {new}: the list has {page.count(b"### ")} entries: hold this against docs/emulation.md of its commit', file=sys.stderr)
    rows = sorted(corpus(options.only and options.only.split(',')), key=lambda row: int(row['bytes']))
    rows = [row for row in rows if (folder / row['file']).exists()]
    results = []
    with tempfile.TemporaryDirectory(dir=folder) as scratch, concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        out = kept or Path(scratch)
        out.mkdir(parents=True, exist_ok=True)
        for done in concurrent.futures.as_completed([pool.submit(measure, row, folder, new, base, out) for row in rows]):
            results.append(done.result())
            print(f"# {len(results)} of {len(rows)}: {results[-1]['file']}", file=sys.stderr, flush=True)
    results.sort(key=lambda result: result['file'])
    fields = ['file', *(f'odk-{r}' for r in RELEASES if base), 'default', *(['new lines', 'gone lines'] if base else []),
              'lost', 'made up', 'undeclared']
    table = csv.DictWriter(sys.stdout, fields, delimiter='\t', restval='', lineterminator='\n')
    table.writeheader()
    table.writerows(results)
    for release in RELEASES if base else ():
        kinds = Counter(result[f'odk-{release}'] for result in results)
        print(f'# ODK {release}: ' + ', '.join(f'{n} {kind}' for kind, n in sorted(kinds.items())), file=sys.stderr)
    written = [result for result in results if result['default'] != 'refused']
    whole = [result for result in written if (result['lost'], result['made up'], result['undeclared']) == (0, 0, 0)]
    print(f'# nothing emulated: {len(written)} of {len(results)} written, {len(whole)} of them read back whole', file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    commands.add_parser('fetch').add_argument('dir')
    measured = commands.add_parser('run')
    measured.add_argument('dir')
    measured.add_argument('new')
    measured.add_argument('--base')
    measured.add_argument('--jobs', type=int, default=4)
    measured.add_argument('--only')
    measured.add_argument('--out')
    compared = commands.add_parser('read-back')
    for name in ('om', 'ontology', 'obo'):
        compared.add_argument(name)
    options = parser.parse_args()
    if options.command == 'fetch':
        fetch(Path(options.dir))
    elif options.command == 'run':
        run(options)
    else:
        back = read_back(options.om, Path(options.ontology), Path(options.obo))
        if back is None:
            sys.exit(f'{options.obo} cannot be read')
        for kind, axioms in zip(('lost', 'made up', 'undeclared'), back):
            print(f'{len(axioms)} {kind}')
            print(''.join(f'  {axiom}\n' for axiom in axioms), end='')


if __name__ == '__main__':
    main()
