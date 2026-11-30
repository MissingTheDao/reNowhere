#!/usr/bin/env python3
"""refpatch_mkall.py <calls.log> <port4 dir> <outdir> (tooling, 2026-11-27): one reference patch per derived c2rs input.
calls.log = every python3 call of a generator run (`cwd|args` per line, from a logging python3 shim on PATH while
c2rs_gen.sh / render_gen.sh / loader_gen.sh run on the clean decompile). A derived input = a c2rs input that is not a raw
decompile file (tools/c2rs_in/*.c, decomp/dec3|dec5/fixed/*.c, the pseudo-address files); its base = the decompile file at
the start of its fixer chain (make_*.py src -> out pairs; sed-only repairs: render_gen.sh's src() choice, dec5 for loader).
Patches go to <outdir>/<same relative path>.rp (tools/refpatch.py make)."""
import os, re, subprocess, sys
log, P, O = sys.argv[1:4]
norm = lambda p: os.path.normpath(os.path.join(P, p))
src_of, finals = {}, []
for l in open(log):
    cwd, args = l.rstrip('\n').split('|', 1); a = args.split()
    if not a: continue
    if 'make_' in a[0]:
        r = a[1:]
        for s, o in zip(r[0::2], r[1::2]):
            if s != o and '/fixed/' not in s: src_of[norm(o)] = norm(s)
    elif a[0].endswith('c2rs.py') and not a[1].startswith('--'):
        finals.append(norm(a[1]))
D = norm('../decomp')
DEC3 = re.search(r'^DEC3="([^"]*)"', open(os.path.join(P, 'tools/render_gen.sh')).read(), re.M)[1].split()
def base(f):
    seen = set()
    while f in src_of and f not in seen: seen.add(f); f = src_of[f]
    if '/fixed/' in f or '/c2rs_in/' in f:       # sed-only repair: the render generator's src() choice
        a = os.path.basename(f); d = os.path.basename(os.path.dirname(os.path.dirname(f)))
        if d == 'dec3':   # render_gen.sh src(): dec3 only for its DEC3 list, else dec2
            d = 'dec3' if a[:-2] in DEC3 else 'dec2'
        f = os.path.join(D, d, a)
    return f
n = bad = 0
for f in sorted(set(finals)):
    if re.search(r'/decomp/dec\d/[0-9a-f]{8}\.c$', f) and f not in src_of: continue   # raw decompile
    b = base(f); rel = os.path.relpath(f, os.path.dirname(P)).replace('decomp/', '').replace('port4/tools/', '')
    rp = os.path.join(O, rel[:-2] + '.rp'); os.makedirs(os.path.dirname(rp), exist_ok=True)
    s = subprocess.run(['python3', os.path.join(os.path.dirname(__file__), 'refpatch.py'), 'make', b, f, rp], capture_output=True, text=True)
    print(os.path.relpath(b, os.path.dirname(P)), '->', rel, '|', (s.stdout or s.stderr).strip().split(': ', 1)[-1]); n += 1; bad += s.returncode != 0
print(n, 'patches,', bad, 'failed')
