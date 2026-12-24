#!/usr/bin/env python3
"""classfix_test.py EXE (perf04 2026-12-16, hand-written: short test; advisor 11:40, FINDINGS P7 close): regression test of the
c2rs class fix (signed_concats: a CONCAT11 whose low byte is a (byte)-cast local, sign-extended by movsx). Runs c2rs on the loader
input dec5/fixed/0042e7a0 exactly as tools/gen_game.py's gen_loader does (its own helpers and options, the exe's asm types,
RENOWHERE_DECOMP = the reference decompile) and asserts: the three "CONCAT11 at stack -830 sign-extended (movsx)" notes and the
two stores in their sign-extended form (... as u16) as i16) as i32). Run in port4. Exit 0 = PASS."""
import os, sys
sys.path.insert(0, 'tools')
import gen_game as g
exe = sys.argv[1]
row = [r for r in g.LOADER_FNS if r[0] == 'dec5/fixed/0042e7a0']
assert len(row) == 1, 'classfix: the loader row dec5/fixed/0042e7a0 is not in gen_game.LOADER_FNS'
lf = ' '.join(os.path.basename(s) for s, o in g.LOADER_FNS)
env = dict(os.environ, C2RS_DEC3=g.DEC + '/dec5', C2RS_DEC3_FNS=lf)
std = ['--calls', 'tools/c2rs_calls/common.py', '--calls', 'tools/c2rs_calls/render.py', '--calls', 'tools/c2rs_calls/loader.py',
       '--asm-types', exe, '--ghidra-types', g.DEC + '/globaltypes.tsv', '--gen', g.LOADER_GEN]
s, o = row[0]
out = g.c2rs_many([([g.src_path(s)] + g.nan_args(s) + g.opts(o) + std, env)])[0].decode()
fails = []
n830 = out.count('CONCAT11 at stack -830 sign-extended (movsx)')
if n830 != 3: fails.append('notes: %d x "CONCAT11 at stack -830 sign-extended (movsx)", want 3' % n830)
store1 = 'mem.set_u32((iVar11.wrapping_add(0xci32) as u32), ((((((((mem.u8(__f.0.wrapping_add(0x1e).wrapping_add(1)) as u32) & 0xff) << 8) | (((mem.u16(__f.0.wrapping_add(0x1e)) as u8) as u32) & 0xff)) as u16) as i16) as i32) as u32));'
store2 = 'mem.set_u16(0x4b237cu32, ((((((((mem.u8(__f.0.wrapping_add(0x1e).wrapping_add(1)) as u32) & 0xff) << 8) | (((mem.u16(__f.0.wrapping_add(0x1e)) as u8) as u32) & 0xff)) as u16) as i16) as i32).wrapping_add('
for name, pat in (('store to param+0xc', store1), ('store to 0x4b237c', store2)):
    if pat not in out: fails.append('%s: the sign-extended form is missing' % name)
if fails:
    print('classfix: FAIL: ' + '; '.join(fails)); sys.exit(1)
print('classfix: PASS (0042e7a0: 3 sign-extended CONCAT11 notes, both stores sign-extended)')
