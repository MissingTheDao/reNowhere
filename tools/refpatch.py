#!/usr/bin/env python3
"""refpatch.py: a hand edit of a text file (SOURCE -> OUTPUT) stored as a reference patch that holds no SOURCE text.

Every piece of OUTPUT found in SOURCE is stored as a reference (line, column span); only text not in SOURCE is stored
literally (own scaffolding). Applying the patch to the same SOURCE (SHA-256 checked) rebuilds OUTPUT byte-identical.
Game-agnostic tooling (first use: reNowhere's decompile input fixers, 2026-11-27; draft by the local model, rewritten).

  refpatch.py make  <source> <output> <patch>   encode, verify by decoding, print a summary
  refpatch.py apply <source> <patch>... <output> check hashes, rebuild OUTPUT; with several patches (variants of one
                                               target, e.g. per decompiler platform) the one whose src hash matches
  refpatch.py lint  <patch>... [--deny REGEX]   list literal pieces that look like decompiler output (exit 1 if any)

Format: `refpatch 1`, `src <sha256>`, `out <sha256>`, `lines <n>`, then one record per OUTPUT line (split on '\\n'):
  =N | =N-M          whole SOURCE line(s) N..M (1-based)
  : piece piece ...  concatenation; piece = @N.A.B (SOURCE line N, chars [A:B)) or a JSON string literal
"""
import argparse, bisect, hashlib, json, re, sys

DENY = (r'\b(?:FUN|DAT|LAB|PTR|SUB|switchD|caseD|thunk)_[0-9A-Fa-f]|\b_DAT_|'
        r'\b(?:[a-z]{1,3}Var\d+|local_[0-9a-f]+|param_\d+|extraout_\w+|in_\w+|unaff_\w+)\b|\b0x[0-9a-fA-F]{3,}\b')
MINREF = 3


def read_text(path):
    b = open(path, 'rb').read()
    return b, b.decode('utf-8', errors='surrogateescape')


def sha(b):
    return hashlib.sha256(b).hexdigest()


def encode(src, out):
    """src, out: lists of lines. Returns the record strings."""
    where = {}
    for n, t in enumerate(src, 1):
        where.setdefault(t, []).append(n)
    joined = '\n'.join(src)
    starts = [0]
    for t in src[:-1]:
        starts.append(starts[-1] + len(t) + 1)

    def locate(s, prev):
        # prefer the current / next source line, else the first occurrence
        for n in (prev, prev + 1):
            if 1 <= n <= len(src):
                c = src[n - 1].find(s)
                if c >= 0:
                    return n, c
        off = joined.find(s)
        n = bisect.bisect_right(starts, off)
        return n, off - starts[n - 1]

    recs, prev, i = [], 0, 0
    while i < len(out):
        t = out[i]
        if t in where and t != '':
            cand = where[t]
            n = prev + 1 if prev + 1 in cand else next((c for c in cand if c > prev), cand[0])
            m = n
            while i + 1 < len(out) and m + 1 <= len(src) and out[i + 1] == src[m]:
                i += 1; m += 1
            recs.append(f'={n}' if m == n else f'={n}-{m}')
            prev = m; i += 1
            continue
        pieces, lit, j = [], '', 0
        while j < len(t):
            k = j
            while k < len(t) and t[j:k + 1] in joined:
                k += 1
            if k - j >= MINREF:
                if lit:
                    pieces.append(json.dumps(lit, ensure_ascii=True)); lit = ''
                n, c = locate(t[j:k], prev)
                pieces.append(f'@{n}.{c}.{c + k - j}')
                prev = n; j = k
            else:
                lit += t[j]; j += 1
        if lit:
            pieces.append(json.dumps(lit, ensure_ascii=True))
        recs.append(':' + ''.join(' ' + p for p in pieces))
        i += 1
    return recs


def parse_pieces(s):
    dec, out, i = json.JSONDecoder(), [], 0
    while i < len(s):
        if s[i] == ' ':
            i += 1
        elif s[i] == '@':
            m = re.match(r'@(\d+)\.(\d+)\.(\d+)', s[i:])
            out.append((int(m[1]), int(m[2]), int(m[3]))); i += m.end()
        else:
            v, i = dec.raw_decode(s, i)
            out.append(v)
    return out


def decode(src, recs):
    out = []
    for r in recs:
        if r.startswith('='):
            a, _, b = r[1:].partition('-')
            out.extend(src[int(a) - 1:int(b or a)])
        elif r.startswith(':'):
            out.append(''.join(src[p[0] - 1][p[1]:p[2]] if isinstance(p, tuple) else p for p in parse_pieces(r[1:])))
        else:
            raise ValueError('bad record %r' % r)
    return out


def read_patch(path):
    L = read_text(path)[1].split('\n')
    if L[0] != 'refpatch 1':
        sys.exit(f'{path}: not a refpatch')
    hdr = {k: v for k, v in (x.split(' ', 1) for x in L[1:4])}
    recs = [r for r in L[4:] if r != '']
    return hdr, recs


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest='cmd', required=True)
    p = sp.add_parser('make'); p.add_argument('source'); p.add_argument('output'); p.add_argument('patch')
    p = sp.add_parser('apply'); p.add_argument('source'); p.add_argument('patch', nargs='+'); p.add_argument('output')
    p = sp.add_parser('lint'); p.add_argument('patch', nargs='+'); p.add_argument('--deny', default=DENY)
    a = ap.parse_args()
    if a.cmd == 'make':
        sb, st = read_text(a.source); ob, ot = read_text(a.output)
        src, out = st.split('\n'), ot.split('\n')
        recs = encode(src, out)
        if '\n'.join(decode(src, recs)) != ot:
            sys.exit(f'{a.patch}: encoder self-check failed')
        open(a.patch, 'w', encoding='utf-8', newline='\n').write(
            f'refpatch 1\nsrc {sha(sb)}\nout {sha(ob)}\nlines {len(out)}\n' + ''.join(r + '\n' for r in recs))
        lits = sum(len(x) for r in recs if r.startswith(':') for x in parse_pieces(r[1:]) if isinstance(x, str))
        refs = sum(1 for r in recs if r.startswith(':') for x in parse_pieces(r[1:]) if isinstance(x, tuple))
        print(f'{a.patch}: {len(out)} lines, {sum(1 for r in recs if r[0] == "=")} copy records, {refs} refs, '
              f'{lits} literal chars')
    elif a.cmd == 'apply':
        sb, st = read_text(a.source)
        for path in a.patch:
            hdr, recs = read_patch(path)
            if sha(sb) == hdr['src']:
                break
        else:
            # exit 4: the source is not one the patches were made for (gen_game / build_game: the decompile differs)
            print(f'{" ".join(a.patch)}: no patch for this source ({a.source}, sha256 {sha(sb)})', file=sys.stderr)
            sys.exit(4)
        ob = '\n'.join(decode(st.split('\n'), recs)).encode('utf-8', errors='surrogateescape')
        if sha(ob) != hdr['out']:
            sys.exit(f'{path}: output hash mismatch')
        open(a.output, 'wb').write(ob)
    else:
        deny, bad = re.compile(a.deny), 0
        for path in a.patch:
            for n, r in enumerate(read_patch(path)[1], 1):
                if r.startswith(':'):
                    for x in parse_pieces(r[1:]):
                        if isinstance(x, str) and deny.search(x):
                            print(f'{path}:{n}: {x}'); bad += 1
        sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
