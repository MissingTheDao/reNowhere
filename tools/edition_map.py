#!/usr/bin/env python3
"""edition_map.py (developer tool, needs both executables): the code-address map between the US v1.6 bugs.exe (the port's
canonical addresses) and another edition's bugs.exe, as blocks of identical code (relocated operands and rel32 branch
operands masked), the exact translation of every relocated code pointer, and the import slots: see the header the
tool writes. Addresses only, no bytes. Data addresses are not mapped: every edition checked so far has the US data
layout; --check verifies that the edition's .rdata/.data, translated, equal the US bytes (edition-agnostic: the next
edition needs only its exe and this tool).
Usage: edition_map.py US_EXE OTHER_EXE OUT.tsv [--check]
Hand-written (model held), reviewed."""
import hashlib, struct, sys
import pefile

K = 16   # anchor length (masked bytes)


def load(p):
    pe = pefile.PE(p)
    base = pe.OPTIONAL_HEADER.ImageBase
    img = bytes(pe.get_memory_mapped_image())
    rel = set()
    for blk in pe.DIRECTORY_ENTRY_BASERELOC:
        for e in blk.entries:
            if e.type == 3:
                rel.add(e.rva + base)
    text = next(s for s in pe.sections if s.Name.rstrip(b'\0') == b'.text')
    lo = base + text.VirtualAddress
    hi = lo + text.Misc_VirtualSize
    iat = {}
    for d in pe.DIRECTORY_ENTRY_IMPORT:
        for imp in d.imports:
            iat[imp.address] = '%s!%s' % (d.dll.decode().upper(), imp.name.decode() if imp.name else '#%d' % imp.ordinal)
    return dict(base=base, img=img, rel=rel, lo=lo, hi=hi, iat=iat, sha=hashlib.sha256(open(p, 'rb').read()).hexdigest())


def masked(x):
    """the .text bytes with relocated dwords and rel32 operands (call/jmp/jcc) replaced by None"""
    b = x['img'][x['lo'] - x['base']:x['hi'] - x['base']]
    m = list(b)
    for i in range(len(b)):
        if x['lo'] + i in x['rel']:
            m[i:i + 4] = [None] * 4
    for i in range(len(b) - 5):
        if m[i] is not None and (b[i] in (0xe8, 0xe9) or (b[i] == 0x0f and 0x80 <= b[i + 1] <= 0x8f)):
            o = i + (2 if b[i] == 0x0f else 1)
            m[o:o + 4] = [None] * 4
    return m


def key(m, i):
    return tuple(m[i:i + K])


def blocks(us, eu):
    mu, me = masked(us), masked(eu)
    idx = {}
    for j in range(len(me) - K):
        k = key(me, j)
        if sum(v is None for v in k) > K // 2:
            continue
        idx[k] = -1 if k in idx else j   # -1: not unique
    # every unique anchor extended both ways; then the longest runs first, non-overlapping on both sides
    cand, i = [], 0
    while i < len(mu) - K:
        j = idx.get(key(mu, i), -1)
        if j < 0:
            i += 1
            continue
        a, b = i, j
        while a > 0 and b > 0 and mu[a - 1] == me[b - 1]:
            a -= 1; b -= 1
        e = i + K
        while e < len(mu) and j + (e - i) < len(me) and mu[e] == me[j + (e - i)]:
            e += 1
        cand.append((e - a, a, b))
        i = e
    used_u, used_e, out = [False] * len(mu), [False] * len(me), []
    for n, a, b in sorted(cand, key=lambda c: (-c[0], c[1])):
        t = 0
        while t < n:   # the parts still free on both sides, each at least 8 bytes
            while t < n and (used_u[a + t] or used_e[b + t]):
                t += 1
            s = t
            while t < n and not used_u[a + t] and not used_e[b + t]:
                t += 1
            if t - s >= 8:
                for q in range(s, t):
                    used_u[a + q] = used_e[b + q] = True
                out.append((a + s, b + s, t - s))
    out.sort()
    bl = [trim(us, us['lo'] + a, eu['lo'] + b, n) for a, b, n in out]
    bl = [x for x in bl if x[2] >= 8]
    return bl + entries(us, eu, bl)


def entry_like(x, a):
    """a function start as Ghidra's AddMissing.java finds them: 16-aligned, after padding or a ret, not padding itself"""
    i = a - x['base']
    return a % 16 == 0 and x['img'][i] not in (0x90, 0xcc, 0) and x['img'][i - 1] in (0x90, 0xcc, 0xc3)


def trim(us, a, b, n):
    """a block that runs over a function boundary by less than an anchor matched the next (or previous) function's first
    bytes by chance (a common prologue after the padding): cut that piece off"""
    cuts = [t for t in range(1, n) if entry_like(us, a + t)]
    if cuts and n - cuts[-1] < K:
        n = cuts[-1]
    if cuts and cuts[0] < K and cuts[0] < n:
        a, b, n = a + cuts[0], b + cuts[0], n - cuts[0]
    return a, b, n


def entries(us, eu, bl):
    """entry points of changed functions (their first bytes differ, so no block covers them): the targets of the direct
    calls inside the blocks, where every call site agrees (one-byte rows)"""
    U, E, base = us['img'], eu['img'], us['base']
    seen, bad = {}, set()
    for a, b, n in bl:
        for i in range(n - 4):
            if U[a + i - base] != 0xe8 or a + i + 1 in us['rel']:
                continue
            tu = struct.unpack_from('<i', U, a + i + 1 - base)[0] + a + i + 5
            te = struct.unpack_from('<i', E, b + i + 1 - base)[0] + b + i + 5
            if not (us['lo'] <= tu < us['hi']) or tu - te == a - b or covered(bl, tu):
                continue   # identical operand (not a call or same target) or already mapped
            if seen.setdefault(tu, te) != te:
                bad.add(tu)
        for i in range(n):   # relocated operands pointing into .text (jump tables, code pointers)
            if a + i not in us['rel']:
                continue
            tu = struct.unpack_from('<I', U, a + i - base)[0]
            te = struct.unpack_from('<I', E, b + i - base)[0]
            if us['lo'] <= tu < us['hi'] and not covered(bl, tu) and seen.setdefault(tu, te) != te:
                bad.add(tu)
    # code pointers in the data at the same address on both sides (the data layout is the same): the script tables
    for x in sorted(us['rel'] & eu['rel']):
        if us['hi'] <= x < 0x9cc000:
            tu = struct.unpack_from('<I', U, x - base)[0]
            te = struct.unpack_from('<I', E, x - base)[0]
            if us['lo'] <= tu < us['hi'] and not covered(bl, tu) and seen.setdefault(tu, te) != te:
                bad.add(tu)
    return [(u, e, 1) for u, e in sorted(seen.items()) if u not in bad]


def covered(bl, x):
    return any(a <= x < a + n for a, _, n in bl)


SYNTH_IAT = 0x9ccf00   # import slots the US exe does not have get canonical slots from here on (outside the US IAT)


def ed2us_blocks(bl, x):
    for u, e, n in bl:
        if e <= x < e + n:
            return u + x - e
    return None


def pointers(us, eu, bl):
    """every relocated dword of the edition (.text, .rdata, .data) whose value is a code address -> its US address, as
    explicit rows (the loader and the checks translate by exact value only). Raises on a value without a counterpart."""
    E, base, out, bad, edonly = eu['img'], eu['base'], {}, [], []
    for x in sorted(eu['rel']):
        v = struct.unpack_from('<I', E, x - base)[0]
        if eu['lo'] <= v < eu['hi'] and v not in out:
            u = ed2us_blocks(bl, v)
            if u is not None:
                out[v] = u
            elif not (eu['lo'] <= x < eu['hi']) or ed2us_blocks([b for b in bl if b[2] > 1], x) is not None:
                bad.append((x, v))   # stored in the data, or in code identical to the US code: must have a US address
            else:
                edonly.append((x, v))   # inside code only this edition has (a changed function's own jump table)
    if bad:
        raise SystemExit('code pointers without a US address: ' + ', '.join('%08x@%08x' % (v, x) for x, v in bad))
    if edonly:
        print('edition-only code pointers (inside changed code): ' + ' '.join('%08x@%08x' % (v, x) for x, v in edonly))
    return out


def check(us, eu, ptr, iat):
    """dev-side equivalence: the edition's .rdata/.data with every code pointer and import slot translated must equal the
    US bytes; returns the differing ranges"""
    E = bytearray(eu['img'])
    U, base = us['img'], us['base']
    for x in eu['rel']:
        if eu['hi'] <= x < 0x9cc000:
            v = struct.unpack_from('<I', E, x - base)[0]
            if v in ptr:
                struct.pack_into('<I', E, x - base, ptr[v])
            elif v in iat:
                struct.pack_into('<I', E, x - base, iat[v])
    d, i, hi = [], eu['hi'], 0x9cc000
    i = 0x45c000
    while i < hi:
        if U[i - base] != E[i - base]:
            j = i
            while j < hi and U[j - base] != E[j - base]:
                j += 1
            d.append((i, j - i))
            i = j
        else:
            i += 1
    return d


def main():
    a = sys.argv[1:]
    us, eu = load(a[0]), load(a[1])
    bl = blocks(us, eu)
    covered = sum(n for _, _, n in bl if n > 1)
    ptr = pointers(us, eu, bl)
    names = {n: s for s, n in us['iat'].items()}
    iat, extra = {}, sorted(set(eu['iat'].values()) - set(names))
    for slot, n in sorted(eu['iat'].items()):
        iat[slot] = names[n] if n in names else SYNTH_IAT + 4 * extra.index(n)
    with open(a[2], 'w', encoding='utf-8', newline='\n') as f:
        f.write('# code-address map US v1.6 %s -> edition %s (tools/edition_map.py). Rows: blk us ed length (identical code,\n'
                '# for the decompile rename); ptr us ed (every relocated code pointer of the edition, exact); iat us ed name\n'
                '# (import slots; slots from %08x on have no US import). Addresses only.\n' % (us['sha'][:16], eu['sha'], SYNTH_IAT))
        for u, e, n in bl:
            f.write('blk\t%08x\t%08x\t%x\n' % (u, e, n))
        for e, u in sorted(ptr.items(), key=lambda t: t[1]):
            f.write('ptr\t%08x\t%08x\n' % (u, e))
        for e, u in sorted(iat.items(), key=lambda t: t[1]):
            f.write('iat\t%08x\t%08x\t%s\n' % (u, e, eu['iat'][e]))
    print('%d blocks, %d of %d US .text bytes mapped; %d code pointers; %d import slots (no US slot: %s)' % (
        len(bl), covered, us['hi'] - us['lo'], len(ptr), len(iat), extra))
    if '--check' in a:
        d = check(us, eu, ptr, iat)
        print('data after translation differs from US in %d ranges: %s' % (len(d), ' '.join('%08x+%d' % r for r in d)))


if __name__ == '__main__':
    main()
