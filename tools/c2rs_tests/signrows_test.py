#!/usr/bin/env python3
"""signrows_test.py EXE (perf04 2026-12-17, hand-written, local model paused; advisor: sub-piece fix): regression test of the
fact-backed row of the AIFF parser 0x41e950. The facts: the original sign-extends its five 16-bit stack words at 0x41eaa9
[esp+0x22], 0x41eb83 [esp+0x20], 0x41ebcd [esp+0x1c], 0x41ec64 [esp+0x1e], 0x41ec7c [esp+0x1a] (objdump of EXE). The row
(gen_game LOADER_FNS 'dec5/fixed/0041e950', --localtypes local_186/188/18a/18c/18e = short) must make c2rs, run as
gen_game.gen_loader runs it, emit exactly one `(mem.i16(__f.0.wrapping_add(K)) as i32)` for K = 0x12 0x10 0xc 0xe 0xa (the
five locals' frame offsets) and no `mem.u16(__f.0.wrapping_add(K))`. Run in port4 with RENOWHERE_DECOMP. Exit 0 = PASS."""
import os, re, subprocess, sys
sys.path.insert(0, 'tools')
import gen_game as g
exe = sys.argv[1]
fails = []
FACTS = {0x41eaa9: 0x22, 0x41eb83: 0x20, 0x41ebcd: 0x1c, 0x41ec64: 0x1e, 0x41ec7c: 0x1a}
asm = subprocess.run(['objdump', '-d', '-M', 'intel', '--start-address=0x41e950', '--stop-address=0x41edb0', exe],
                     capture_output=True, text=True).stdout
for a, off in FACTS.items():
    if not re.search(r'^\s*%x:.*movsx\s+\w+,WORD PTR \[esp\+0x%x\]' % (a, off), asm, re.M):
        fails.append('asm %#x: not movsx WORD [esp+%#x]' % (a, off))
r = [x for x in g.LOADER_FNS if x[0] == 'dec5/fixed/0041e950']
if len(r) != 1: fails.append('the row dec5/fixed/0041e950 is not in gen_game.LOADER_FNS exactly once')
else:
    s, o = r[0]
    want_o = ['--localtypes', 'local_186=short,local_188=short,local_18a=short,local_18c=short,local_18e=short']
    if o != want_o: fails.append('row options %r' % (o,))
    lf = ' '.join(os.path.basename(x) for x, _ in g.LOADER_FNS)
    env = dict(os.environ, C2RS_DEC3=g.DEC + '/dec5', C2RS_DEC3_FNS=lf)
    std = ['--calls', 'tools/c2rs_calls/common.py', '--calls', 'tools/c2rs_calls/render.py', '--calls', 'tools/c2rs_calls/loader.py',
           '--asm-types', exe, '--ghidra-types', g.DEC + '/globaltypes.tsv', '--gen', g.LOADER_GEN]
    out = g.c2rs_many([([g.src_path(s)] + g.nan_args(s) + g.opts(o) + std, env)])[0].decode()
    for k in ('0x12', '0x10', '0xc', '0xe', '0xa'):
        n = out.count('(mem.i16(__f.0.wrapping_add(%s)) as i32)' % k)
        if n != 1: fails.append('local at %s: %d sign-extended reads, want 1' % (k, n))
        if 'mem.u16(__f.0.wrapping_add(%s))' % k in out: fails.append('local at %s: a zero-extended read is left' % k)
if fails:
    print('signrows: FAIL: ' + '; '.join(fails)); sys.exit(1)
print('signrows: PASS (5 movsx facts in the asm; 5 sign-extended reads, no zero-extended one)')
