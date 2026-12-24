#!/usr/bin/env python3
"""edition.py: the bugs.exe editions the build accepts and the code-address translation between an edition and the port's
canonical addresses (the US v1.6 executable's). Data addresses are the same in every listed edition (checked by
tools/edition_map.py); code addresses differ, so a non-US decompile is renamed to US addresses after Ghidra
(normalize_decomp) and the Ghidra scripts' function lists are translated before it (translate_list).
The maps (tools/editions/<name>.tsv) hold addresses only, keyed to the edition's sha256.
Usage: edition.py EXE   (prints the edition name, exit 2 when unsupported)
Hand-written (model held), reviewed."""
import bisect, hashlib, os, re, struct, sys

TOOLS = os.path.dirname(os.path.abspath(__file__))
TEXT = (0x401000, 0x45c000)   # .text in every edition (same section layout)

# name: (sha256 of bugs.exe, map file or None for the canonical edition, label)
EDITIONS = {
    'us16': (open(os.path.join(TOOLS, 'ghidra', 'bugs.exe.sha256')).read().strip()[:64], None, 'US v1.6'),
    'eu10': ('74ab71e175a3f186460582cf5b870c2d216ff10d7fedd683b960aa59269f1be4', 'eu10.tsv', 'Europe v1.0'),
}


def sha_file(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def identify(exe):
    """the edition name of this bugs.exe, or None"""
    s = sha_file(exe)
    return next((n for n, e in EDITIONS.items() if e[0] == s), None)


class AddrMap:
    """code addresses edition <-> US. Blocks of identical code map offset-preserving; one-byte rows are entry points of
    changed functions and jump tables. An address outside every block has no counterpart (None)."""

    def __init__(self, name):
        sha, fname, _ = EDITIONS[name]
        rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(TOOLS, 'editions', fname)) if not l.startswith('#')]
        head = open(os.path.join(TOOLS, 'editions', fname)).readline()
        if sha not in head:
            raise SystemExit('%s: map is not keyed to the %s executable' % (fname, name))
        bl = [(int(r[1], 16), int(r[2], 16), int(r[3], 16)) for r in rows if r[0] == 'blk']
        self.ptr = {int(r[2], 16): int(r[1], 16) for r in rows if r[0] == 'ptr'}   # exact: edition value -> US
        self.iat = {int(r[2], 16): int(r[1], 16) for r in rows if r[0] == 'iat'}
        self.u = sorted(bl)
        self.e = sorted((e, u, n) for u, e, n in bl)
        self.uk = [b[0] for b in self.u]
        self.ek = [b[0] for b in self.e]

    @staticmethod
    def _look(keys, bl, x):
        k = bisect.bisect_right(keys, x) - 1
        if k >= 0 and bl[k][0] <= x < bl[k][0] + bl[k][2]:
            return bl[k][1] + x - bl[k][0]
        return None

    def us2ed(self, x):
        return self._look(self.uk, self.u, x)

    def ed2us(self, x):
        return self._look(self.ek, self.e, x)


def load(name):
    return None if EDITIONS[name][1] is None else AddrMap(name)


# an 8-digit code address inside an identifier (FUN_, LAB_, switchD_, joined_r0x, code_r0x, thunk_FUN_ ...) or a 0x literal
# (8 digits, or 6 as Ghidra prints a pushed return address / callback argument: 0x44fc00)
ADDR = re.compile(r'(?<=[_x])(00[0-9a-f]{6}|(?<=0x)4[0-5][0-9a-f]{4})(?![0-9a-fA-F])')


def translate_text(s, m, missing=None):
    """every code address of the edition in a decompile text -> the US address; addresses without a counterpart
    (code that exists only in this edition) stay and are counted in `missing`"""
    def sub(mo):
        x = int(mo.group(1), 16)
        if not TEXT[0] <= x < TEXT[1]:
            return mo.group(1)
        u = m.ed2us(x)
        if u is None:
            if missing is not None:
                missing[x] = missing.get(x, 0) + 1
            return mo.group(1)
        return ('%08x' if len(mo.group(1)) == 8 else '%x') % u
    return ADDR.sub(sub, s)


def translate_list(src, dst, m):
    """a function-list file (first field an 8-digit US address, '#' comments) -> the same list in edition addresses"""
    out = []
    for line in open(src):
        f = line.split(None, 1)
        if f and re.fullmatch(r'[0-9a-f]{8}', f[0]):
            e = m.us2ed(int(f[0], 16))
            if e is None:
                raise SystemExit('%s: %s has no counterpart in this edition' % (os.path.basename(src), f[0]))
            line = '%08x' % e + line[8:]
        out.append(line)
    with open(dst, 'w', encoding='utf-8', newline='\n') as f:
        f.write(''.join(out))


def relocs(d):
    """the relocated dword addresses (VAs) of a PE32 image (base relocation directory, HIGHLOW entries)"""
    u16 = lambda o: struct.unpack_from('<H', d, o)[0]
    u32 = lambda o: struct.unpack_from('<I', d, o)[0]
    nt = u32(0x3c); opt = nt + 24; base = u32(opt + 28)
    rva, size = u32(opt + 136), u32(opt + 140)
    sec = opt + u16(nt + 20)
    off = next((u32(s + 20) + rva - u32(s + 12)) for s in (sec + 40 * i for i in range(u16(nt + 6)))
               if u32(s + 12) <= rva < u32(s + 12) + u32(s + 8))
    out, p, end = [], off, off + size
    while p + 8 <= end:
        page, n = u32(p), u32(p + 4)
        if n < 8:
            break
        out += [base + page + (e & 0xfff) for e in (u16(p + 8 + 2 * i) for i in range((n - 8) // 2)) if e >> 12 == 3]
        p += n
    return base, out


def write_us_view(exe, dst, m):
    """a copy of the edition's exe whose relocated code pointers inside .text (jump tables, code addresses as operands)
    hold the US addresses (exact ptr rows): the disassembly c2rs reads of code the editions share is then the US one.
    Data (.rdata/.data) is unchanged."""
    d = bytearray(open(exe, 'rb').read())
    base, rel = relocs(d)
    off = lambda va: va - base - 0x1000 + 0x400   # .text: RVA 0x1000 at file offset 0x400 in every listed edition
    n = 0
    for r in rel:
        if TEXT[0] <= r < TEXT[1] - 3:
            v = struct.unpack_from('<I', d, off(r))[0]
            if v in m.ptr:
                struct.pack_into('<I', d, off(r), m.ptr[v])
                n += 1
    with open(dst, 'wb') as f:
        f.write(d)
    return n


def translate_pins(srcs, dst, m):
    """pin files (US addresses: tools/ghidra/pins.txt, tools/editions/<ed>.pins.tsv) -> ApplyPins.java's input in
    edition addresses: data rows unchanged (same data layout; a later file's row for the same address wins), func rows
    translated (a row without a counterpart is an error)"""
    out, data = [], {}
    for line in (l for src in srcs if os.path.isfile(src) for l in open(src, encoding='utf-8')):
        f = line.split()
        if not f or f[0].startswith('#'):
            continue
        if f[0] == 'func':
            e = m.us2ed(int(f[1][1:], 16))
            if e is None:
                raise SystemExit('pin %s: no counterpart in this edition' % line.strip())
            f[1] = f[1][0] + '%08x' % e
        elif f[0] == 'data':
            data[f[1]] = ' '.join(f) + '\n'
            continue
        else:
            raise SystemExit('pin %s: unknown row kind' % line.strip())
        out.append(' '.join(f) + '\n')
    with open(dst, 'w', encoding='utf-8', newline='\n') as o:
        o.write(''.join(out + [data[k] for k in sorted(data)]))


def normalize_decomp(work, m):
    """rename the decompile in `work` (dec*/<addr>.c, globaltypes*.tsv) from edition to US code addresses. Returns the
    edition-only addresses still present (address -> count) and the files whose address has no counterpart."""
    missing, orphans = {}, []
    for d in sorted(os.listdir(work)):
        p = os.path.join(work, d)
        if not (d.startswith('dec') and os.path.isdir(p)):
            continue
        files = sorted(f for f in os.listdir(p) if re.fullmatch(r'[0-9a-f]{8}\.c', f))
        new = {}
        for f in files:
            u = m.ed2us(int(f[:8], 16))
            if u is None:
                orphans.append('%s/%s' % (d, f))
                u = int(f[:8], 16)
            text = translate_text(open(os.path.join(p, f), encoding='utf-8', errors='surrogateescape').read(), m, missing)
            new['%08x.c' % u] = text
        if len(new) != len(files):
            raise SystemExit('%s: two functions map to one US address' % d)
        for f in files:
            os.remove(os.path.join(p, f))
        for f, text in new.items():
            with open(os.path.join(p, f), 'w', encoding='utf-8', errors='surrogateescape', newline='') as o:
                o.write(text)
    for f in sorted(os.listdir(work)):
        if f.startswith('globaltypes') and f.endswith('.tsv'):
            p = os.path.join(work, f)
            rows = []
            for line in open(p, encoding='utf-8', newline=''):
                c = line.split('\t')   # func, name, addr, type, signed: the bare address columns too
                for k in (0, 2):
                    if k < len(c) and re.fullmatch(r'00[0-9a-f]{6}', c[k]):
                        c[k] = translate_text('_' + c[k], m, missing)[1:]
                rows.append(translate_text('\t'.join(c), m, missing))
            with open(p, 'w', encoding='utf-8', newline='') as o:
                o.write(''.join(rows))
    return missing, orphans


if __name__ == '__main__':
    n = identify(sys.argv[1])
    print(n or 'unsupported')
    sys.exit(0 if n else 2)
