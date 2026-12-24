# c2rs semantic tests: (C function in Ghidra style, [(args, expected return)]) - expected values computed by hand
# for 32-bit x86 C (MSVC 6). Run: tools/c2rs_tests/run.sh (generates sim/src/gen/selftest.rs, then cargo test).
CASES = [
 ("int t_sdiv(int param_1,int param_2) { return param_1 / param_2; }", [((-7, 2), -3), ((7, -2), -3), ((-8, 3), -2)]),
 ("int t_srem(int param_1,int param_2) { return param_1 % param_2; }", [((-7, 2), -1), ((7, -2), 1)]),
 ("uint t_udiv(uint param_1,uint param_2) { return param_1 / param_2; }", [((0xfffffff9, 2), 0x7ffffffc)]),
 ("int t_char(int param_1) { return (int)(char)param_1; }", [((0xff, ), -1), ((0x7f, ), 127), ((0x180, ), -128)]),
 ("int t_byte(int param_1) { return (int)(byte)param_1; }", [((0xff, ), 255), ((-1, ), 255)]),
 ("int t_short(int param_1) { short s; s = (short)param_1; return s + 1; }", [((0x8000, ), -32767), ((0x12345, ), 0x2346)]),
 ("int t_ushort(int param_1) { ushort s; s = (ushort)param_1; return s + 1; }", [((0x8000, ), 0x8001), ((-1, ), 0x10000)]),
 ("int t_mixcmp(int param_1,uint param_2) { return param_1 < param_2; }", [((-1, 1), 0), ((1, 2), 1)]),
 ("int t_sar(int param_1) { return param_1 >> 2; }", [((-16, ), -4), ((-1, ), -1), ((17, ), 4)]),
 ("uint t_shr(uint param_1) { return param_1 >> 2; }", [((0xfffffff0, ), 0x3ffffffc)]),
 ("int t_shlmask(int param_1,int param_2) { return param_1 << param_2; }", [((1, 33), 2), ((3, 31), -0x80000000)]),
 ("int t_wrap(int param_1) { return param_1 * 0x10000 + 0x7fffffff; }", [((0x8000, ), -1)]),
 ("int t_sub(uint param_1) { return (int)(param_1 >> 8) & 0xff; }", [((0x11223344, ), 0x33)]),
 ("int t_piece(uint param_1) { uint x; x = param_1; return (int)x._1_1_; }", [((0x11223344, ), 0x33)]),
 ("uint t_concat22(int param_1,int param_2) { return CONCAT22((short)param_1,(short)param_2); }", [((0x1234, 0xabcd), 0x1234abcd), ((-1, 0), 0xffff0000)]),
 ("uint t_concat31(int param_1,int param_2) { return CONCAT31(param_1,(char)param_2); }", [((0x123456, 0x78), 0x12345678)]),
 ("int t_sub41(uint param_1) { return (int)SUB41(param_1,2); }", [((0x11223344, ), 0x22)]),
 ("int t_neg(uint param_1) { return (-(uint)(param_1 != 0) & 0x30) + 5; }", [((5, ), 0x35), ((0, ), 5)]),
 ("int t_comma(int param_1) { int a; int b; a = 0; if ((b = param_1 + 1, a = b * 2, a) == 6) { return b; } return a; }", [((2, ), 3), ((5, ), 12)]),
 ("int t_dowhile(int param_1) { int i; int n; i = 0; n = 0; do { i = i + 1; if (i == 2) continue; n = n + i; } while (i < param_1); return n; }",
  [((4, ), 8), ((1, ), 1)]),
 ("int t_charlit(int param_1) { char c; c = (char)param_1; if (c == '\\0') { return 7; } return c == '\\x01'; }", [((0, ), 7), ((1, ), 1), ((2, ), 0)]),
 ("int t_ptr(int *param_1) { return param_1[3] + *(short *)((int)param_1 + 2) + (int)*(char *)(param_1 + 1); }", 'PTR'),
 ("int t_ptrw(short *param_1) { param_1[2] = 0x1234; *(int *)(param_1 + 4) = -1; *(char *)((int)param_1 + 1) = 0x80; return *(int *)param_1; }", 'PTRW'),
 # switch: fallthrough, default in the middle falling into a later case, break (hand-computed)
 ("int t_switch(int param_1) { int r; r = 0; switch(param_1) { case 1: r = r + 1; case 2: r = r + 10; break; default: r = r + 100; case 5: r = r + 1000; break; case 7: r = 7; } return r; }",
  [((1, ), 11), ((2, ), 10), ((5, ), 1000), ((3, ), 1100), ((7, ), 7)]),
 # continue inside a switch belongs to the loop; break leaves only the switch
 ("int t_swloop(int param_1) { int i; int n; n = 0; for (i = 0; i < param_1; i = i + 1) { switch(i) { case 1: continue; case 2: n = n + 100; break; default: n = n + 1; } n = n + 10; } return n; }",
  [((4, ), 132), ((2, ), 11)]),
 ("int t_carry4(uint param_1,uint param_2) { return CARRY4(param_1,param_2); }", [((0xffffffff, 1), 1), ((0x7fffffff, 1), 0), ((0x80000000, 0x80000000), 1)]),
 # floats (x87 at 53-bit precision): f32 rounding only at stores to memory (stack locals are memory)
 ("int t_fstore(int param_1) { float local_8; local_8 = (float)param_1; return (int)local_8; }", [((16777217, ), 16777216), ((-16777217, ), -16777216), ((3, ), 3)]),
 ("int t_freg(int param_1) { float fVar1; fVar1 = (float)param_1; return (int)fVar1; }", [((16777217, ), 16777217)]),
 ("int t_ftrunc(int param_1,int param_2) { return (int)((float)param_1 / (float)param_2); }", [((-7, 2), -3), ((7, 2), 3), ((-1, 3), 0)]),
 ("int t_fnan(int param_1) { float fVar1; fVar1 = (float)param_1 / (float)param_1; if (fVar1 < fVar1) { return 1; } if (fVar1 == fVar1) { return 2; } return (int)fVar1 + 3; }", [((0, ), 3), ((5, ), 2)]),
 ("int t_fnegzero(int param_1) { float fVar1; fVar1 = (float)param_1 * (float)-1; if (fVar1 == (float)0) { return (int)((float)1 / fVar1) + 7; } return 9; }", [((0, ), 7), ((2, ), 9)]),
 ("int t_fround(int param_1,int param_2) { return (int)ROUND((float)param_1 / (float)param_2); }", [((5, 2), 2), ((7, 2), 4), ((-5, 2), -2), ((11, 4), 3)]),
]

# per-case c2rs options (2026-12-17, as a2m's selftest OPTS): a case whose code needs a translator option gets it here.
# A float compare needs an x87 NaN class since 41ee728; same classes as a2m's selftest (F: the compare is false on NaN).
OPTS = {'t_fnan': ['--nanclass', '0=F,1=F'], 't_fnegzero': ['--nanclass', '0=F']}
