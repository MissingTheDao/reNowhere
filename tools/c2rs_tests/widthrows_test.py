#!/usr/bin/env python3
"""widthrows_test.py EXE (perf04 2026-12-16, hand-written, local model down; advisor 14:00, Stage B option B): regression test of
the two fact-backed generator-row type overrides. Runs c2rs on both inputs exactly as tools/gen_game.py does (its rows, helpers
and options; RENOWHERE_DECOMP = the reference decompile) and asserts EVERY emitted access to the overridden global, one per asm
instruction that touches it (asm list: 14 in 0x4065e0, 1 in 0x4474b0 plus a byte read the decompile folds away):
  0x4065e0, global 0x4b2368 (row --global 0x004b2368=ushort retypes the decompile's 2-byte name only):
    4 x `inc WORD` (0x4067e7 0x406b67 0x406e72 0x406ec2)     -> 4 x 16-bit increment (set_u16 of u16 + 1)
    4 x `mov dword, eax` = 0 (0x406842 0x4069b1 0x406bd2 0x406d3d) -> 4 x set_i32(.., 0): the 4-byte name stays 32-bit
    6 x `mov WORD, bx` = 0 (0x406819 0x4068d2 0x406988 0x406b9e 0x406c5e 0x406d14) -> 5 x `& 0xffff0000` and 1 x `0x4b236a << 16`:
      4-byte stores that write the upper word back unchanged (value-equivalent; kept as they are)
    and no other access to 0x4b2368..0x4b236b (in particular no 32-bit increment).
  0x4474b0, global 0x4b39b0 (row --global 0x004b39b0=ushort): `mov WORD [0x4b39b0], dx` (0x447559) -> exactly one
    set_u16(0x4b39b0, 0) and no other access to 0x4b39b0..0x4b39b3 (a 4-byte store would clear the Jump press-window
    counter 0x4b39b2).
Run in port4. Exit 0 = PASS."""
import os, re, sys
sys.path.insert(0, 'tools')
import gen_game as g
exe = sys.argv[1]
fails = []


def row(tbl, name, s):
    r = [x for x in tbl if x[0] == s]
    if len(r) != 1: fails.append('%s: the row %s is not in gen_game.%s exactly once' % (name, s, name)); return None
    return r[0]


def accesses(out, lo, hi):
    """every access to [lo, hi) at a constant address: each store statement `mem.set_*(A, ..);` with A in range (text up to its
    `;`), and each read `mem.*(A)` in range that lies outside those statements (as its own token)"""
    got, spans = [], []
    for m in re.finditer(r'mem\.set_\w+\(0x([0-9a-f]+)u32', out):
        if lo <= int(m.group(1), 16) < hi:
            e = out.index(';', m.start()) + 1; got.append(out[m.start():e]); spans.append((m.start(), e))
    for m in re.finditer(r'mem\.(?!set_)\w+\(0x([0-9a-f]+)u32', out):
        if lo <= int(m.group(1), 16) < hi and not any(a <= m.start() < b for a, b in spans): got.append(m.group(0))
    return got


def want(name, got, table):
    for pat, n in table:
        k = got.count(pat)
        if k != n: fails.append('%s: %d x %r, want %d' % (name, k, pat, n))
    extra = [x for x in got if x not in [p for p, _ in table]]
    if extra: fails.append('%s: unexpected accesses %s' % (name, sorted(set(extra))[:3]))


# 0x4065e0 (sim row), as gen_game.gen_sim runs it
r = row(g.SIM_FNS, 'SIM_FNS', 'c2rs_in/004065e0')
if r:
    if r[1] != ['--global', '0x004b2368=ushort']: fails.append('0x4065e0: row options %r' % (r[1],))
    std = ['--calls', 'tools/c2rs_calls/common.py', '--asm-types', exe, '--ghidra-types', g.DEC + '/globaltypes.tsv', '--gen', g.SIM_GEN]
    s, o = r
    out = g.c2rs_many([([g.src_path(s)] + g.nan_args(s) + g.opts(o) + std,)])[0].decode()
    want('0x4065e0', accesses(out, 0x4b2368, 0x4b236c), [
        ('mem.set_u16(0x4b2368u32, ((mem.u16(0x4b2368u32) as i32).wrapping_add(1i32) as u16));', 4),
        ('mem.set_i32(0x4b2368u32, 0i32);', 4),
        ('mem.set_i32(0x4b2368u32, (((mem.i32(0x4b2368u32) as u32) & 0xffff0000u32) as i32));', 5),
        ('mem.set_i32(0x4b2368u32, ((mem.i32(0x4b236au32) as u32).wrapping_shl((0x10i32 as u32)) as i32));', 1)])

# 0x4474b0 (loader row), as gen_game.gen_loader runs it
r = row(g.LOADER_FNS, 'LOADER_FNS', 'dec5/004474b0')
if r:
    if r[1] != ['--global', '0x004b39b0=ushort']: fails.append('0x4474b0: row options %r' % (r[1],))
    lf = ' '.join(os.path.basename(s) for s, o in g.LOADER_FNS)
    env = dict(os.environ, C2RS_DEC3=g.DEC + '/dec5', C2RS_DEC3_FNS=lf)
    std = ['--calls', 'tools/c2rs_calls/common.py', '--calls', 'tools/c2rs_calls/render.py', '--calls', 'tools/c2rs_calls/loader.py',
           '--asm-types', exe, '--ghidra-types', g.DEC + '/globaltypes.tsv', '--gen', g.LOADER_GEN]
    s, o = r
    out = g.c2rs_many([([g.src_path(s)] + g.nan_args(s) + g.opts(o) + std, env)])[0].decode()
    want('0x4474b0', accesses(out, 0x4b39b0, 0x4b39b4), [('mem.set_u16(0x4b39b0u32, (0i32 as u16));', 1)])

if fails:
    print('widthrows: FAIL: ' + '; '.join(fails)); sys.exit(1)
print('widthrows: PASS (0x4065e0: 4 x 16-bit increment, 4 x 32-bit store of 0, 6 x upper-word-preserving store, nothing else; '
      '0x4474b0: one 16-bit store, nothing else)')
