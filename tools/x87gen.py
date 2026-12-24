#!/usr/bin/env python3
"""x87gen.py: translates x87 math helper routines (e.g. a CRT's acos / pow) from a 32-bit Windows PE executable into Rust
over the a2m-x87 crate's emulated machine (a2m_x87::machine), instruction by instruction. Game-agnostic: everything
program-specific comes from the executable and a helper table; the output module is player-side (it embeds data read from
the user's executable) and is never committed.

Hand-written by Claude 2026-12-07 (the local model was down).

Usage: x87gen.py <exe> <helpers.tsv> -o <out.rs> [--crate a2m_x87] [--coverage]

Helper table (TSV, '#' comments, fields separated by tabs or spaces):
  entry   <name> <addr> fpu_args=<n> [sha256=<hex>]   a routine to translate: its FPU-stack argument count (the last
                                                      loaded is ST0) and, optionally, the expected hash of its bytes
  role    <addr> <role>                               a call target that is not translated: the generator emits the
                                                      role's semantics at each call (roles: matherr, the C runtime's
                                                      user-replaceable _matherr hook)
  global  <addr> <len>                                runtime data of the program (errno, flags, ...): every read and
                                                      write of [addr, addr+len) goes through Env::read32 / write32
                                                      instead of being embedded (len a multiple of 4)
  import  <slot> <name> panic|noop [args=<n>] [ret=<v>]
                                                      an indirect call through an import slot of the exe (the name is
                                                      checked against the import table): panic = reached only on a
                                                      path the machine does not model (the call panics with the name);
                                                      noop = no effect on any result: Env::import(name, the n stack
                                                      arguments), EAX = v, the callee pops the n arguments (stdcall)
  const   <addr> <len>                                data in a writable section that the routines only read and that
                                                      the program never changes: embedded like read-only data
Read-only section data (ds:ADDR operands) is embedded without a row; a read of writable data with no const/global row, a
write outside the stack and the global rows, an indirect call through an undeclared import slot, an unknown instruction or addressing form, an indirect call, an indirect jump other than a bounded jump table (below) or
an unmapped call target stops generation with the address.

Jump tables: `jmp dword ptr [reg*4+TABLE]` is translated when the two instructions straight before it are
`cmp reg, N` and `ja` (N + 1 entries) or `jae`/`jnb` (N entries), the table lies in the exe's file bytes (read-only data,
or a const row) and every entry is code; nothing may branch, return or enter between the cmp and the jump (the bound
cannot be bypassed). It becomes a match over the targets. Anything else (no bound, another form) stops.

The hash of an entry is the sha256 of its translated instructions (address as u32 LE + bytes, in address order) followed
by every embedded constant (address + bytes, in address order). Without an expected hash the generator prints it.

Decoding needs no external tool: a table-driven IA-32 decoder for the instruction subset of CRT x87 helpers gives
objdump-style Intel text; an opcode or form outside its tables stops generation with the address and the bytes. The x87
arithmetic register forms are translated from the opcode bytes, not from their mnemonics.
"""
import argparse, hashlib, re, struct, sys


class GenError(Exception):
    pass


# ---------------------------------------------------------------- PE image
class PE:
    def __init__(self, path):
        self.path = path
        d = open(path, 'rb').read(); self.d = d
        pe = struct.unpack_from('<I', d, 0x3c)[0]
        if d[pe:pe + 4] != b'PE\0\0' or struct.unpack_from('<H', d, pe + 24)[0] != 0x10b:
            raise GenError('not a PE32 executable')
        ns, opt = struct.unpack_from('<H', d, pe + 6)[0], struct.unpack_from('<H', d, pe + 20)[0]
        self.base = struct.unpack_from('<I', d, pe + 24 + 28)[0]
        self.secs = []
        for i in range(ns):
            o = pe + 24 + opt + 40 * i
            vs, va, rs, ro = struct.unpack_from('<IIII', d, o + 8); ch = struct.unpack_from('<I', d, o + 36)[0]
            self.secs.append((self.base + va, vs or rs, ro, rs, ch))

    def imports(self):
        """{iat slot address: 'DLL!name'} from the import directory"""
        d = self.d; pe = struct.unpack_from('<I', d, 0x3c)[0]
        rva = struct.unpack_from('<I', d, pe + 24 + 104)[0]
        out = {}
        if not rva:
            return out
        def cstr(a):
            b = self.read(a, 1)   # bounds check
            s = self.secs and self.sec(a); o = s[2] + a - s[0]
            return d[o:d.index(b'\0', o)].decode('latin-1')
        k = self.base + rva
        while True:
            ilt, _, _, name, iat = struct.unpack('<IIIII', self.read(k, 20))
            if not name:
                break
            dll = cstr(self.base + name); j = 0
            while True:
                e = struct.unpack('<I', self.read(self.base + (ilt or iat) + 4 * j, 4))[0]
                if not e:
                    break
                out[self.base + iat + 4 * j] = dll + '!' + ('#%d' % (e & 0xffff) if e & 0x80000000 else cstr(self.base + e + 2))
                j += 1
            k += 20
        return out

    def sec(self, a):
        for s in self.secs:
            if s[0] <= a < s[0] + s[1]:
                return s
        return None

    def writable(self, a):
        s = self.sec(a)
        return s is not None and bool(s[4] & 0x80000000)

    def read(self, a, n):
        s = self.sec(a)
        if s is None or a + n > s[0] + s[1]:
            raise GenError('address %#x (%d bytes) outside the image' % (a, n))
        o = a - s[0]
        if o + n > s[3]:
            raise GenError('address %#x (%d bytes) is uninitialised data (no file bytes)' % (a, n))
        return self.d[s[2] + o:s[2] + o + n]


# ---------------------------------------------------------------- helper table
class Table:
    def __init__(self, path):
        self.entries, self.roles, self.globals, self.consts, self.imports = [], {}, {}, [], {}
        for ln, line in enumerate(open(path), 1):
            line = line.split('#', 1)[0].strip()
            if not line:
                continue
            f = line.split()
            try:
                if f[0] == 'entry':
                    kv = dict(x.split('=', 1) for x in f[3:])
                    self.entries.append(dict(name=f[1], addr=int(f[2], 16), fpu_args=int(kv.get('fpu_args', '0')), sha256=kv.get('sha256')))
                elif f[0] == 'role':
                    self.roles[int(f[1], 16)] = f[2]
                elif f[0] == 'global':
                    n = int(f[2], 0)
                    if n <= 0 or n % 4 or int(f[1], 16) % 4:
                        raise ValueError('global regions are whole aligned dwords')
                    self.globals[int(f[1], 16)] = n
                elif f[0] == 'import':
                    kv = dict(x.split('=', 1) for x in f[4:])
                    if f[3] not in ('panic', 'noop'):
                        raise ValueError('import mode panic or noop')
                    self.imports[int(f[1], 16)] = dict(name=f[2], mode=f[3], args=int(kv.get('args', '0')), ret=int(kv.get('ret', '0'), 0))
                elif f[0] == 'const':
                    self.consts.append((int(f[1], 16), int(f[2], 0)))
                else:
                    raise ValueError('unknown row kind ' + f[0])
            except (ValueError, IndexError) as e:
                raise GenError('%s:%d: %s' % (path, ln, e))
        for r in self.roles.values():
            if r not in ROLES:
                raise GenError('unknown role %s (known: %s)' % (r, ', '.join(sorted(ROLES))))


# role -> Rust statement at the call site (the machine at the call instruction, no return address pushed)
ROLES = {
    'matherr': 'roles::matherr(m, env);',
}


# ---------------------------------------------------------------- decoding
class Insn:
    def __init__(self, addr, size, mn, ops, raw):
        self.addr, self.size, self.mn, self.ops, self.raw = addr, size, mn, ops, raw

    def __repr__(self):
        return '%#x: %s %s' % (self.addr, self.mn, ','.join(self.ops))


# IA-32 decoding: a table-driven decoder for the instruction subset that CRT x87 helpers use. Its text follows GNU
# objdump's Intel syntax (`objdump -d -M intel`, mnemonic + comma-separated operands), which the translator parses; an
# opcode, sub-opcode, prefix or addressing form outside the tables stops generation with the address and the bytes.
R8 = ['al', 'cl', 'dl', 'bl', 'ah', 'ch', 'dh', 'bh']
ALU = ['add', 'or', 'adc', 'sbb', 'and', 'sub', 'xor', 'cmp']
CC = ['o', 'no', 'b', 'ae', 'e', 'ne', 'be', 'a', 's', 'ns', 'p', 'np', 'l', 'ge', 'le', 'g']
PTR = {'b': 'BYTE PTR ', 'w': 'WORD PTR ', 'd': 'DWORD PTR ', 'q': 'QWORD PTR ', 't': 'TBYTE PTR ', 'n': ''}

# Operand kinds: E<s> modrm register or memory (b byte, w word, v dword or word with 0x66), G<s> the modrm reg field,
# M<s> memory only (n: no size, as for lea / fsave), I<s> immediate (Ibs: imm8 sign-extended to v), J<s> relative
# target, Z<s> the register in the low three opcode bits, A<s> the accumulator, O<s> an absolute moffs32, ONE the
# literal 1 of the shift-by-one forms. A spec is (mnemonic, operand kinds, 0x66 allowed).
def _s(mn, ops='', w=False):
    return (mn, tuple(ops.split()), w)


ONE_BYTE = {
    0x05: _s('add', 'Av Iv', True), 0x09: _s('or', 'Ev Gv', True), 0x0b: _s('or', 'Gv Ev', True),
    0x0c: _s('or', 'Ab Ib'), 0x0d: _s('or', 'Av Iv', True), 0x1b: _s('sbb', 'Gv Ev', True),
    0x23: _s('and', 'Gv Ev', True), 0x24: _s('and', 'Ab Ib'), 0x25: _s('and', 'Av Iv', True),
    0x2b: _s('sub', 'Gv Ev', True), 0x33: _s('xor', 'Gv Ev', True), 0x3b: _s('cmp', 'Gv Ev', True),
    0x3d: _s('cmp', 'Av Iv', True),
    0x68: _s('push', 'Iv'), 0x6a: _s('push', 'Ibs'),
    0x84: _s('test', 'Eb Gb'), 0x85: _s('test', 'Ev Gv', True), 0x89: _s('mov', 'Ev Gv', True),
    0x8a: _s('mov', 'Gb Eb'), 0x8b: _s('mov', 'Gv Ev', True), 0x8d: _s('lea', 'Gv Mn'),
    0x9e: _s('sahf'), 0xa1: _s('mov', 'Av Ov', True), 0xa8: _s('test', 'Ab Ib'), 0xa9: _s('test', 'Av Iv', True),
    0xc3: _s('ret'), 0xc9: _s('leave'), 0xe8: _s('call', 'Jv'), 0xe9: _s('jmp', 'Jv'), 0xeb: _s('jmp', 'Jb'),
    0x80: {r: _s(ALU[r], 'Eb Ib') for r in range(8)},
    0x81: {r: _s(ALU[r], 'Ev Iv', True) for r in range(8)},
    0x83: {r: _s(ALU[r], 'Ev Ibs', True) for r in range(8)},
    0xc0: {4: _s('shl', 'Eb Ib'), 5: _s('shr', 'Eb Ib'), 7: _s('sar', 'Eb Ib')},
    0xc1: {4: _s('shl', 'Ev Ib', True), 5: _s('shr', 'Ev Ib', True), 7: _s('sar', 'Ev Ib', True)},
    0xd1: {4: _s('shl', 'Ev ONE', True), 5: _s('shr', 'Ev ONE', True), 7: _s('sar', 'Ev ONE', True)},
    0xc7: {0: _s('mov', 'Ev Iv', True)},
    0xf6: {0: _s('test', 'Eb Ib')},
    0xf7: {0: _s('test', 'Ev Iv', True), 2: _s('not', 'Ev', True), 3: _s('neg', 'Ev', True)},
    0xfe: {0: _s('inc', 'Eb'), 1: _s('dec', 'Eb')},
    0xff: {2: _s('call', 'Ed'), 4: _s('jmp', 'Ed')},
}
for _k in range(8):
    ONE_BYTE[0x40 + _k] = _s('inc', 'Zv', True)
    ONE_BYTE[0x48 + _k] = _s('dec', 'Zv', True)
    ONE_BYTE[0x50 + _k] = _s('push', 'Zd')
    ONE_BYTE[0x58 + _k] = _s('pop', 'Zd')
    ONE_BYTE[0xb0 + _k] = _s('mov', 'Zb Ib')
    ONE_BYTE[0xb8 + _k] = _s('mov', 'Zv Iv', True)
for _k in range(16):
    ONE_BYTE[0x70 + _k] = _s('j' + CC[_k], 'Jb')
TWO_BYTE = {0xa4: _s('shld', 'Ev Gv Ib', True), 0xbf: _s('movsx', 'Gv Ew', True)}
for _k in range(16):
    TWO_BYTE[0x80 + _k] = _s('j' + CC[_k], 'Jv')
    TWO_BYTE[0x90 + _k] = {0: _s('set' + CC[_k], 'Eb')}

# x87 (escape opcodes D8..DF). Memory forms by (escape, modrm reg): (mnemonic, operand size).
FARITH = ['fadd', 'fmul', 'fcom', 'fcomp', 'fsub', 'fsubr', 'fdiv', 'fdivr']
X87_MEM = {(0xd8, r): (FARITH[r], 'd') for r in range(8)}
X87_MEM.update({(0xdc, r): (FARITH[r], 'q') for r in range(8)})
X87_MEM.update({
    (0xd9, 0): ('fld', 'd'), (0xd9, 2): ('fst', 'd'), (0xd9, 3): ('fstp', 'd'), (0xd9, 5): ('fldcw', 'w'),
    (0xd9, 7): ('fnstcw', 'w'),
    (0xdb, 0): ('fild', 'd'), (0xdb, 2): ('fist', 'd'), (0xdb, 3): ('fistp', 'd'), (0xdb, 5): ('fld', 't'),
    (0xdb, 7): ('fstp', 't'),
    (0xdd, 0): ('fld', 'q'), (0xdd, 2): ('fst', 'q'), (0xdd, 3): ('fstp', 'q'), (0xdd, 4): ('frstor', 'n'),
    (0xdd, 6): ('fnsave', 'n'), (0xdd, 7): ('fnstsw', 'w'),
    (0xdf, 2): ('fist', 'w'), (0xdf, 3): ('fistp', 'w'),
})
# register forms by (escape, modrm reg) over ST(i): (mnemonic, operand pattern)
X87_REG = {(0xd8, r): (FARITH[r], 'st(i)' if r in (2, 3) else 'st,st(i)') for r in range(8)}
X87_REG.update({(0xdc, r): (mn, 'st(i),st') for r, mn in
                {0: 'fadd', 1: 'fmul', 4: 'fsubr', 5: 'fsub', 6: 'fdivr', 7: 'fdiv'}.items()})
X87_REG.update({(0xde, r): (mn, 'st(i),st') for r, mn in
                {0: 'faddp', 1: 'fmulp', 4: 'fsubrp', 5: 'fsubp', 6: 'fdivrp', 7: 'fdivp'}.items()})
X87_REG.update({(0xd9, 0): ('fld', 'st(i)'), (0xd9, 1): ('fxch', 'st(i)'), (0xdd, 2): ('fst', 'st(i)'),
                (0xdd, 3): ('fstp', 'st(i)'), (0xdd, 4): ('fucom', 'st(i)'), (0xdd, 5): ('fucomp', 'st(i)')})
# exact two-byte register forms
X87_FIXED = {
    (0xd9, 0xe0): ('fchs', ''), (0xd9, 0xe1): ('fabs', ''), (0xd9, 0xe4): ('ftst', ''), (0xd9, 0xe5): ('fxam', ''),
    (0xd9, 0xe8): ('fld1', ''), (0xd9, 0xe9): ('fldl2t', ''), (0xd9, 0xea): ('fldl2e', ''), (0xd9, 0xeb): ('fldpi', ''),
    (0xd9, 0xec): ('fldlg2', ''), (0xd9, 0xed): ('fldln2', ''), (0xd9, 0xee): ('fldz', ''), (0xd9, 0xf0): ('f2xm1', ''),
    (0xd9, 0xf1): ('fyl2x', ''), (0xd9, 0xf3): ('fpatan', ''), (0xd9, 0xfa): ('fsqrt', ''), (0xd9, 0xfc): ('frndint', ''),
    (0xd9, 0xfd): ('fscale', ''), (0xd9, 0xfe): ('fsin', ''), (0xd9, 0xff): ('fcos', ''),
    (0xda, 0xe9): ('fucompp', ''), (0xdb, 0xe2): ('fnclex', ''), (0xde, 0xd9): ('fcompp', ''), (0xdf, 0xe0): ('fnstsw', 'ax'),
}
# with a preceding fwait (0x9b) the no-wait control forms print without their n
FWAIT_NAMES = {'fnstsw': 'fstsw', 'fnstcw': 'fstcw', 'fnsave': 'fsave', 'fnclex': 'fclex'}


class DecodeError(GenError):
    pass


def _modrm(b, k, a):
    """(mod, reg, rm, memory text or None, bytes used) of the ModRM byte at b[k] (32-bit addressing)"""
    def need(n):
        if k + n > len(b):
            raise DecodeError('%#x: instruction runs past the end of the code (bytes %s)' % (a, b.hex()))
    need(1)
    m = b[k]; mod, reg, rm = m >> 6, (m >> 3) & 7, m & 7
    if mod == 3:
        return mod, reg, rm, None, 1
    n = 1; base = index = None; scale = 1; disp = None
    if rm == 4:
        need(2)
        sib = b[k + 1]; n = 2
        scale, ix, bs = 1 << (sib >> 6), (sib >> 3) & 7, sib & 7
        if ix != 4:
            index = ix
        elif bs != 4 or scale != 1:
            raise DecodeError('%#x: SIB form without an index register (bytes %s)' % (a, b[:k + 2].hex()))
        if bs == 5 and mod == 0:
            need(n + 4); disp = struct.unpack_from('<i', b, k + n)[0]; n += 4
        else:
            base = bs
    elif rm == 5 and mod == 0:
        need(5)
        return mod, reg, rm, 'ds:%#x' % struct.unpack_from('<I', b, k + 1)[0], 5
    else:
        base = rm
    if mod == 1:
        need(n + 1); disp = struct.unpack_from('<b', b, k + n)[0]; n += 1
    elif mod == 2:
        need(n + 4); disp = struct.unpack_from('<i', b, k + n)[0]; n += 4
    t = R32[base] if base is not None else ''
    if index is not None:
        t += ('+' if t else '') + '%s*%d' % (R32[index], scale)
    if disp is not None:
        t += ('-%#x' % -disp) if disp < 0 else ('+%#x' % disp)
    return mod, reg, rm, '[%s]' % t, n


def decode(b, a):
    """(size, mnemonic, [operand text]) of the instruction at the start of b (code bytes at address a), in objdump's
    Intel text; DecodeError for anything outside the tables"""
    def bad(why):
        return DecodeError('%#x: %s (bytes %s): outside the x87gen decoder table' % (a, why, b[:8].hex()))
    if not b:
        raise DecodeError('%#x: no code bytes' % a)
    # fwait: one or two in front of an x87 escape are taken into it (as objdump does), otherwise it stands alone
    if b[0] == 0x9b:
        n = 1
        while n < len(b) and n < 3 and b[n] == 0x9b:
            n += 1
        if n <= 2 and n < len(b) and 0xd8 <= b[n] <= 0xdf:
            size, mn, ops = decode_x87(b[n:], a, bad)
            return n + size, FWAIT_NAMES.get(mn, mn), ops
        return 1, 'fwait', []
    k, wide = 0, False
    if b[0] == 0x66:
        wide, k = True, 1
    if k < len(b) and b[k] in (0x66, 0x67, 0xf0, 0xf2, 0xf3, 0x26, 0x2e, 0x36, 0x3e, 0x64, 0x65):
        raise bad('prefix %02x' % b[k])
    if k >= len(b):
        raise bad('prefix without an instruction')
    op = b[k]
    if 0xd8 <= op <= 0xdf:
        if wide:
            raise bad('operand-size prefix on an x87 instruction')
        return decode_x87(b, a, bad)
    if op == 0x0f:
        if k + 1 >= len(b):
            raise bad('truncated two-byte opcode')
        spec, k = TWO_BYTE.get(b[k + 1]), k + 2
        opname = '0f %02x' % b[k - 1]
    else:
        spec, k = ONE_BYTE.get(op), k + 1
        opname = '%02x' % op
    if spec is None:
        raise bad('opcode %s' % opname)
    reg = rmtext = None
    if isinstance(spec, dict) or any(o[0] in 'EGM' for o in spec[1]):
        mod, reg, rm, rmtext, n = _modrm(b, k, a)
        k += n
        if isinstance(spec, dict):
            spec = spec.get(reg)
            if spec is None:
                raise bad('opcode %s /%d' % (opname, reg))
    else:
        mod = rm = None
    mn, kinds, w66 = spec
    if wide and not w66:
        raise bad('operand-size prefix on %s' % mn)
    vbits = 16 if wide else 32

    def imm(n, signed=False):
        nonlocal k
        if k + n > len(b):
            raise bad('truncated immediate')
        v = int.from_bytes(b[k:k + n], 'little', signed=signed); k += n
        return v

    ops, targets = [], []
    for kind in kinds:
        c, s = kind[0], kind[1:]
        bits = {'b': 8, 'w': 16, 'd': 32, 'v': vbits, 'n': None}.get(s[:1])
        def regname(r, bits):
            return {8: R8, 16: R16, 32: R32}[bits][r]
        if kind == 'ONE':
            ops.append('1')
        elif c == 'E':
            if rmtext is None:
                ops.append(regname(rm, bits))
            else:
                ops.append(PTR[{8: 'b', 16: 'w', 32: 'd'}[bits]] + rmtext)
        elif c == 'M':
            if rmtext is None:
                raise bad('register operand where %s needs memory' % mn)
            ops.append(PTR[s] + rmtext)
        elif c == 'G':
            ops.append(regname(reg, bits))
        elif c == 'Z':
            ops.append(regname(op & 7, bits))
        elif c == 'A':
            ops.append(regname(0, bits))
        elif c == 'O':
            ops.append('ds:%#x' % imm(4))
        elif kind == 'Ibs':
            ops.append('%#x' % (imm(1, True) & ((1 << vbits) - 1)))
        elif c == 'I':
            ops.append('%#x' % imm(bits // 8))
        elif c == 'J':
            targets.append(imm(1 if s == 'b' else 4, True))
            ops.append(None)
        else:
            raise bad('operand kind %s' % kind)
    ops = [o if o is not None else '%#x' % ((a + k + targets.pop(0)) & 0xffffffff) for o in ops]
    return k, mn, ops


def decode_x87(b, a, bad):
    if len(b) < 2:
        raise bad('truncated x87 instruction')
    esc = b[0]
    if b[1] >= 0xc0:
        fx = X87_FIXED.get((esc, b[1]))
        if fx:
            return 2, fx[0], [fx[1]] if fx[1] else []
        r = X87_REG.get((esc, (b[1] >> 3) & 7))
        if r is None:
            raise bad('x87 register form %02x %02x' % (esc, b[1]))
        i = b[1] & 7
        return 2, r[0], r[1].replace('st(i)', 'st(%d)' % i).split(',')
    mod, reg, rm, rmtext, n = _modrm(b, 1, a)
    m = X87_MEM.get((esc, reg))
    if m is None:
        raise bad('x87 memory form %02x /%d' % (esc, reg))
    return 1 + n, m[0], [PTR[m[1]] + rmtext]


class Decoder:
    def __init__(self, pe):
        self.pe, self.cache = pe, {}

    def at(self, a):
        if a in self.cache:
            return self.cache[a]
        s = self.pe.sec(a)
        if s is None or not (s[4] & 0x20000000):
            raise GenError('code address %#x is not in an executable section' % a)
        end = s[0] + min(s[1], s[3])
        if a >= end:
            raise GenError('code address %#x has no file bytes' % a)
        b = self.pe.read(a, min(16, end - a))
        size, mn, ops = decode(b, a)
        i = self.cache[a] = Insn(a, size, mn, ops, b[:size])
        return i

# ---------------------------------------------------------------- operands
R32 = ['eax', 'ecx', 'edx', 'ebx', 'esp', 'ebp', 'esi', 'edi']
R16 = ['ax', 'cx', 'dx', 'bx', 'sp', 'bp', 'si', 'di']
R8L = ['al', 'cl', 'dl', 'bl']
R8H = ['ah', 'ch', 'dh', 'bh']
SIZES = {'BYTE': 8, 'WORD': 16, 'DWORD': 32, 'QWORD': 64, 'TBYTE': 80}


class Op:
    pass


def parse_op(s, ia):
    o = Op(); o.text = s
    s = s.strip()
    m = re.fullmatch(r'st(?:\((\d)\))?', s)
    if m:
        o.kind = 'st'; o.i = int(m.group(1) or 0); return o
    if s in R32:
        o.kind, o.reg, o.bits = 'reg', R32.index(s), 32; return o
    if s in R16:
        o.kind, o.reg, o.bits = 'reg', R16.index(s), 16; return o
    if s in R8L:
        o.kind, o.reg, o.bits, o.high = 'reg8', R8L.index(s), 8, False; return o
    if s in R8H:
        o.kind, o.reg, o.bits, o.high = 'reg8', R8H.index(s), 8, True; return o
    m = re.fullmatch(r'0x([0-9a-f]+)|(\d+)', s)
    if m:
        o.kind = 'imm'; o.val = int(m.group(1), 16) if m.group(1) else int(m.group(2)); return o
    m = re.fullmatch(r'(?:(BYTE|WORD|DWORD|QWORD|TBYTE|FWORD|XMMWORD) PTR )?(?:([cdefgs]s):)?(?:\[([^\]]*)\]|0x([0-9a-f]+))', s)
    if m:
        o.kind = 'mem'; o.bits = SIZES.get(m.group(1)) if m.group(1) else None
        if m.group(1) and o.bits is None:
            raise GenError('%#x: unsupported operand size %s' % (ia, m.group(1)))
        seg = m.group(2)
        if seg and seg not in ('ds', 'ss'):
            raise GenError('%#x: segment %s not supported' % (ia, seg))
        o.base = o.index = None; o.scale = 1; o.disp = 0
        if m.group(4):
            o.disp = int(m.group(4), 16)
        else:
            for sign, term in re.findall(r'([+-]?)\s*([^+-]+)', m.group(3).replace(' ', '')):
                if term in R32:
                    if sign == '-':
                        raise GenError('%#x: negative register term' % ia)
                    if o.base is None:
                        o.base = R32.index(term)
                    elif o.index is None:
                        o.index = R32.index(term)
                    else:
                        raise GenError('%#x: addressing form %s' % (ia, s))
                elif re.fullmatch(r'(e\w\w)\*([1248])', term):
                    r, sc = term.split('*')
                    if r not in R32 or o.index is not None:
                        raise GenError('%#x: addressing form %s' % (ia, s))
                    o.index, o.scale = R32.index(r), int(sc)
                elif re.fullmatch(r'0x[0-9a-f]+', term):
                    v = int(term, 16); o.disp += -v if sign == '-' else v
                else:
                    raise GenError('%#x: addressing form %s' % (ia, s))
        o.disp &= 0xffffffff
        o.absolute = o.base is None and o.index is None
        return o
    raise GenError('%#x: operand %r not understood' % (ia, s))


def hx(v):
    return '%#x' % v


# ---------------------------------------------------------------- translation of one entry
COND = {
    'je': 'm.zf', 'jz': 'm.zf', 'jne': '!m.zf', 'jnz': '!m.zf',
    'ja': '!m.cf && !m.zf', 'jnbe': '!m.cf && !m.zf', 'jae': '!m.cf', 'jnb': '!m.cf', 'jnc': '!m.cf',
    'jb': 'm.cf', 'jc': 'm.cf', 'jnae': 'm.cf', 'jbe': 'm.cf || m.zf', 'jna': 'm.cf || m.zf',
    'jl': 'm.sf != m.of', 'jnge': 'm.sf != m.of', 'jge': 'm.sf == m.of', 'jnl': 'm.sf == m.of',
    'jle': 'm.zf || m.sf != m.of', 'jng': 'm.zf || m.sf != m.of', 'jg': '!m.zf && m.sf == m.of', 'jnle': '!m.zf && m.sf == m.of',
    'js': 'm.sf', 'jns': '!m.sf', 'jp': 'm.pf', 'jpe': 'm.pf', 'jnp': '!m.pf', 'jpo': '!m.pf', 'jo': 'm.of', 'jno': '!m.of',
}
BRANCH_END = {'jmp', 'ret'}


class Translator:
    def __init__(self, pe, dec, table):
        self.pe, self.dec, self.t = pe, dec, table
        self.global_reads = []   # (global addr, insn addr)
        self.limits = []         # runtime panics emitted for unmodelled conditions
        self.imports_reached = []   # (name, mode, call address)

    # ---- data operands
    def abs_bytes(self, a, n, ia):
        """bytes of an absolute read; records the constant for the hash"""
        for (g, l) in self.t.globals.items():
            if g < a + n and a < g + l:
                raise GenError('%#x: runtime data %#x read as constant data' % (ia, g))
        if self.pe.writable(a):
            if not any(c <= a and a + n <= c + l for (c, l) in self.t.consts):
                raise GenError('%#x: read of writable data %#x (%d bytes): list it in the helper table as const or global' % (ia, a, n))
        b = self.pe.read(a, n)
        self.consts[a] = b
        return b

    def glob(self, a, n, ia, what):
        """the global row covering [a, a+n), or None if [a, a+n) touches none; a partial overlap stops"""
        for g, l in self.t.globals.items():
            if g <= a and a + n <= g + l:
                self.global_reads.append((what, a, ia))
                return g
            if g < a + n and a < g + l:
                raise GenError('%#x: access %#x (%d bytes) straddles the runtime data row %#x' % (ia, a, n, g))
        return None

    def addr(self, o):
        if o.absolute:
            return hx(o.disp) + 'u32'
        parts = []
        if o.base is not None:
            parts.append('m.r[%d]' % o.base)
        if o.index is not None:
            parts.append('m.r[%d].wrapping_mul(%d)' % (o.index, o.scale))
        e = parts[0]
        for p in parts[1:]:
            e = '%s.wrapping_add(%s)' % (e, p)
        if o.disp:
            e = '%s.wrapping_add(%s)' % (e, hx(o.disp))
        return e

    def rd(self, o, bits, ia):
        if o.kind == 'reg':
            return 'm.r[%d]' % o.reg if o.bits == 32 else '(m.r[%d] & 0xffff)' % o.reg
        if o.kind == 'reg8':
            return 'm.get8(%d, %s)' % (o.reg, 'true' if o.high else 'false')
        if o.kind == 'imm':
            return hx(o.val & ((1 << bits) - 1)) + 'u32'
        if o.kind == 'mem':
            if o.absolute:
                a = o.disp
                if self.glob(a, bits // 8, ia, 'read') is not None:
                    return '(env_read(env, %s, %d) as u32)' % (hx(a), bits // 8)
                v = int.from_bytes(self.abs_bytes(a, bits // 8, ia), 'little')
                return hx(v) + 'u32'
            return 'm.rd%d(%s)' % (bits, self.addr(o))
        raise GenError('%#x: operand %s cannot be read as an integer' % (ia, o.text))

    def wr(self, o, bits, e, ia):
        if o.kind == 'reg':
            return 'm.r[%d] = %s;' % (o.reg, e) if o.bits == 32 else 'm.set16(%d, %s);' % (o.reg, e)
        if o.kind == 'reg8':
            return 'm.set8(%d, %s, %s);' % (o.reg, 'true' if o.high else 'false', e)
        if o.kind == 'mem':
            if o.absolute:
                if self.glob(o.disp, bits // 8, ia, 'write') is None:
                    raise GenError('%#x: write to %#x, outside the stack and the declared runtime data' % (ia, o.disp))
                return 'env_write(env, %s, %d, (%s) as u128);' % (hx(o.disp), bits // 8, e)
            return 'let a = %s; m.wr%d(a, %s);' % (self.addr(o), bits, e)
        raise GenError('%#x: operand %s cannot be written' % (ia, o.text))

    def fmem_load(self, o, bits, ia):
        """an X80 expression for an x87 memory operand (m32 / m64 / m80 real); m32 / m64 loads take their flags in"""
        if o.absolute:
            if self.glob(o.disp, bits // 8, ia, 'read') is not None:
                e = 'env_read(env, %s, %d)' % (hx(o.disp), bits // 8)
                if bits == 80:
                    return 'X80::from_bytes(%s.to_le_bytes()[..10].try_into().unwrap())' % e
                return 'm.ld%d(%s as u%d)' % (bits, e, bits)
            b = self.abs_bytes(o.disp, bits // 8, ia)
            if bits in (32, 64):
                return 'm.ld%d(%s)' % (bits, hx(int.from_bytes(b, 'little')))
            return 'X80::from_bytes([%s])' % ', '.join(hx(x) for x in b)
        a = self.addr(o)
        if bits in (32, 64):
            return 'm.ld%d(m.rd%d(%s))' % (bits, bits, a)
        return 'm.rd80(%s)' % a

    # ---- the control flow of one entry
    def explore(self, entry):
        leaders, todo, insns, calls = set([entry]), [entry], {}, set()
        while todo:
            a = todo.pop()
            while True:
                i = self.dec.at(a)
                insns[a] = i
                mn = i.mn
                nxt = a + i.size
                if mn == '(bad)':
                    raise GenError('%#x: undecodable bytes on a reachable path' % a)
                if mn == 'jmp' and i.ops and parse_op(i.ops[0], a).kind == 'mem':
                    for tg in self.jump_table(i, insns):
                        if tg not in leaders:
                            leaders.add(tg); todo.append(tg)
                    break
                if mn == 'call' and i.ops and parse_op(i.ops[0], a).kind == 'mem':
                    self.import_slot(i)
                    if nxt not in leaders:
                        leaders.add(nxt); todo.append(nxt)
                    break
                if mn in ('jmp', 'call') or mn in COND:
                    o = parse_op(i.ops[0], a) if i.ops else None
                    if o is None or o.kind != 'imm':
                        raise GenError('%#x: indirect %s %s is not supported' % (a, mn, ' '.join(i.ops)))
                    tg = o.val
                    if mn == 'call':
                        if tg not in self.t.roles:
                            if self.pe.sec(tg) is None:
                                raise GenError('%#x: call target %#x is not mapped' % (a, tg))
                            calls.add(tg)
                            if tg not in leaders:
                                leaders.add(tg); todo.append(tg)
                        if nxt not in leaders:
                            leaders.add(nxt); todo.append(nxt)
                        break
                    if tg in self.t.roles:
                        raise GenError('%#x: jump into a role routine %#x' % (a, tg))
                    if tg not in leaders:
                        leaders.add(tg); todo.append(tg)
                    if mn != 'jmp' and nxt not in leaders:
                        leaders.add(nxt); todo.append(nxt)
                    break
                if mn in ('ret', 'int3', 'hlt', 'ud2'):
                    break
                a = nxt
        return leaders, insns

    def import_slot(self, i):
        """the declared import row of `call dword ptr ds:SLOT`; stops when the slot is not an import of the exe, is
        not declared, or its declared name differs from the import table's"""
        o = parse_op(i.ops[0], i.addr)
        if not (o.absolute and o.bits in (None, 32)):
            raise GenError('%#x: indirect call %s is not supported (only calls through import slots)' % (i.addr, i.ops[0]))
        if not hasattr(self, '_imports'):
            self._imports = self.pe.imports()
        name = self._imports.get(o.disp)
        if name is None:
            raise GenError('%#x: indirect call through %#x, which is not an import slot of the exe' % (i.addr, o.disp))
        row = self.t.imports.get(o.disp)
        if row is None:
            raise GenError('%#x: call to the import %s (slot %#x) is not declared in the helper table' % (i.addr, name, o.disp))
        if row['name'] != name.split('!')[-1] and row['name'] != name:
            raise GenError('%#x: slot %#x is %s, the table says %s' % (i.addr, o.disp, name, row['name']))
        self.imports_reached.append((name, row['mode'], i.addr))
        return name, row

    def jump_table(self, i, insns):
        """the targets of an in-exe jump table `jmp dword ptr [reg*4+TABLE]`, bounded by the `cmp reg, N` + `ja`
        (N + 1 entries) or `jae` / `jnb` (N entries) straight before it; anything else stops generation"""
        a = i.addr
        o = parse_op(i.ops[0], a)
        if not (o.kind == 'mem' and o.bits == 32 and o.base is None and o.index is not None and o.scale == 4 and o.disp):
            raise GenError('%#x: indirect jmp %s is not supported (only jmp dword ptr [reg*4+table])' % (a, i.ops[0]))
        prev = lambda x: next((j for j in insns.values() if j.addr + j.size == x), None)
        jc = prev(a); cm = prev(jc.addr) if jc else None
        if jc is None or cm is None or jc.mn not in ('ja', 'jnbe', 'jae', 'jnb') or cm.mn != 'cmp':
            raise GenError('%#x: jump table at %#x without a cmp + ja bound straight before it (unbounded)' % (a, o.disp))
        c0, c1 = [parse_op(x, cm.addr) for x in cm.ops]
        if not (c0.kind == 'reg' and c0.bits == 32 and c0.reg == o.index and c1.kind == 'imm'):
            raise GenError('%#x: jump table bound %s does not compare the index register with a constant' % (a, cm))
        n = c1.val + 1 if jc.mn in ('ja', 'jnbe') else c1.val
        if n <= 0 or n > 4096:
            raise GenError('%#x: jump table bound %d out of range' % (a, n))
        b = self.pe.read(o.disp, 4 * n)   # stops when the table is outside the exe's file bytes
        tg = list(struct.unpack('<%dI' % n, b))
        for t in tg:
            s = self.pe.sec(t)
            if s is None or not (s[4] & 0x20000000):
                raise GenError('%#x: jump table entry %#x is not code in the exe' % (a, t))
            if t in self.t.roles:
                raise GenError('%#x: jump table entry into a role routine %#x' % (a, t))
        self.tables[a] = (o.index, o.disp, tg, jc.addr)
        return tg

    def check_tables(self, entry, insns):
        """the bound check must not be bypassed: no branch, call return or entry lands on the ja or the table jump"""
        for a, (_, _, _, ja) in self.tables.items():
            if a not in insns:
                continue
            guarded = {a, ja}
            if entry in guarded:
                raise GenError('%#x: the entry is a bounded table jump' % a)
            for j in insns.values():
                if j.mn == 'call' and j.addr + j.size in guarded:
                    raise GenError('%#x: a call returns past the jump-table bound (%#x)' % (a, j.addr))
                if (j.mn in ('jmp', 'call') or j.mn in COND) and j.ops:
                    t = parse_op(j.ops[0], j.addr)
                    if t.kind == 'imm' and t.val in guarded:
                        raise GenError('%#x: %#x branches past the jump-table bound' % (a, j.addr))
                if j.addr in self.tables and j.addr != a and set(self.tables[j.addr][2]) & guarded:
                    raise GenError('%#x: a jump table enters past the bound of another' % a)

    def translate(self, ent):
        self.consts = {}
        self.tables = {}
        leaders, insns = self.explore(ent['addr'])
        self.check_tables(ent['addr'], insns)
        h = hashlib.sha256()
        for a in sorted(insns):
            h.update(struct.pack('<I', a) + insns[a].raw)
        blocks = []
        for L in sorted(leaders):
            body, a = [], L
            while True:
                i = insns[a]
                code, term = self.insn(i, insns)
                body.append('// %s' % i)
                body.extend(code)
                if term:
                    break
                a += i.size
                if a in leaders:
                    body.append('pc = %s;' % hx(a))
                    break
            blocks.append((L, body))
        for a in sorted(self.consts):
            h.update(struct.pack('<I', a) + self.consts[a])
        return blocks, h.hexdigest(), len(insns)

    # ---- one instruction -> (Rust lines, block ends)
    def insn(self, i, insns):
        a, mn, nxt = i.addr, i.mn, i.addr + i.size
        ops = [parse_op(x, a) for x in i.ops]
        if mn.startswith('f'):
            return self.fpu(i, ops, insns), False
        def bits_of(*os):
            for o in os:
                if o.kind in ('reg', 'reg8') or (o.kind == 'mem' and o.bits):
                    return o.bits
            raise GenError('%#x: operand size unknown' % a)
        if mn == 'mov':
            b = bits_of(*ops)
            return ['{ let v = %s; %s }' % (self.rd(ops[1], b, a), self.wr(ops[0], b, 'v', a))], False
        if mn in ('movzx', 'movsx'):
            sb = bits_of(ops[1]); v = self.rd(ops[1], sb, a)
            if mn == 'movsx':
                v = '((((%s) << %d) as i32 >> %d) as u32)' % (v, 32 - sb, 32 - sb)
            return ['{ let v = %s; %s }' % (v, self.wr(ops[0], ops[0].bits, 'v', a))], False
        if mn == 'lea':
            if ops[1].kind != 'mem':
                raise GenError('%#x: lea without memory operand' % a)
            return ['{ let v = %s; %s }' % (self.addr(ops[1]), self.wr(ops[0], 32, 'v', a))], False
        if mn in ('adc', 'sbb'):
            b = bits_of(*ops)
            return ['{ let x = %s; let y = %s; let v = m.%s(x, y, %d); %s }' % (self.rd(ops[0], b, a), self.rd(ops[1], b, a), mn, b, self.wr(ops[0], b, 'v', a))], False
        if mn in ('add', 'sub', 'cmp', 'and', 'or', 'xor', 'test'):
            b = bits_of(*ops)
            x, y = self.rd(ops[0], b, a), self.rd(ops[1], b, a)
            if mn in ('add', 'sub', 'cmp'):
                f = {'add': 'add', 'sub': 'sub', 'cmp': 'sub'}[mn]
                e = 'm.%s(x, y, %d)' % (f, b)
            else:
                e = 'm.logic(x %s y, %d)' % ({'and': '&', 'or': '|', 'xor': '^', 'test': '&'}[mn], b)
            if mn in ('cmp', 'test'):
                return ['{ let x = %s; let y = %s; %s; }' % (x, y, e)], False
            return ['{ let x = %s; let y = %s; let v = %s; %s }' % (x, y, e, self.wr(ops[0], b, 'v', a))], False
        if mn in ('inc', 'dec', 'neg', 'not'):
            b = bits_of(ops[0]); x = self.rd(ops[0], b, a)
            e = 'm.%s(x, %d)' % (mn, b) if mn != 'not' else '!x & %s' % hx((1 << b) - 1)
            return ['{ let x = %s; let v = %s; %s }' % (x, e, self.wr(ops[0], b, 'v', a))], False
        if mn in ('shl', 'sal', 'shr', 'sar'):
            b = bits_of(ops[0]); x = self.rd(ops[0], b, a)
            n = '1u32' if len(ops) == 1 else self.rd(ops[1], 8, a)
            f = {'shl': 'shl', 'sal': 'shl', 'shr': 'shr', 'sar': 'sar'}[mn]
            return ['{ let x = %s; let n = %s; let v = m.%s(x, n, %d); %s }' % (x, n, f, b, self.wr(ops[0], b, 'v', a))], False
        if mn in ('shld', 'shrd'):
            if bits_of(ops[0]) != 32:
                raise GenError('%#x: 16-bit %s' % (a, mn))
            return ['{ let x = %s; let y = %s; let n = %s; let v = m.%s(x, y, n); %s }' % (
                self.rd(ops[0], 32, a), self.rd(ops[1], 32, a), self.rd(ops[2], 8, a), mn, self.wr(ops[0], 32, 'v', a))], False
        if mn == 'push':
            o = ops[0]
            if o.kind in ('reg', 'reg8') and o.bits != 32 or o.kind == 'mem' and o.bits not in (None, 32):
                raise GenError('%#x: push of a non-dword' % a)
            return ['{ let v = %s; m.push32(v); }' % self.rd(o, 32, a)], False
        if mn == 'pop':
            if bits_of(ops[0]) != 32:
                raise GenError('%#x: pop of a non-dword' % a)
            if ops[0].kind == 'mem':
                raise GenError('%#x: pop to memory' % a)
            return ['{ let v = m.pop32(); %s }' % self.wr(ops[0], 32, 'v', a)], False
        if mn == 'leave':
            return ['m.r[4] = m.r[5]; m.r[5] = m.pop32();'], False
        if mn == 'sahf':
            return ['m.sahf();'], False
        if mn.startswith('set') and ('j' + mn[3:]) in COND:
            return ['{ let v = (%s) as u32; %s }' % (COND['j' + mn[3:]], self.wr(ops[0], 8, 'v', a))], False
        if mn == 'cdq':
            return ['m.r[2] = ((m.r[0] as i32) >> 31) as u32;'], False
        if mn == 'xchg':
            b = bits_of(*ops)
            return ['{ let x = %s; let y = %s; %s %s }' % (self.rd(ops[0], b, a), self.rd(ops[1], b, a),
                     self.wr(ops[0], b, 'y', a), self.wr(ops[1], b, 'x', a))], False
        if mn in ('nop', 'fwait', 'wait'):
            return [], False
        if mn in ('int3', 'hlt', 'ud2'):
            self.limits.append('%#x: %s reached' % (a, mn))
            return ['panic!("x87gen: %s at %#x reached");' % (mn, a)], True
        if mn == 'ret':
            n = ops[0].val if ops else 0
            return ['pc = m.pop32();' + (' m.r[4] = m.r[4].wrapping_add(%s);' % hx(n) if n else '')], True
        if mn == 'jmp' and ops[0].kind == 'mem':
            reg, tab, tg, _ = self.tables[a]
            self.abs_bytes(tab, 4 * len(tg), a)   # the table goes into the hash like other embedded data
            arms = ' '.join('%d => %s,' % (k, hx(t)) for k, t in enumerate(tg))
            return ['pc = match m.r[%d] { %s _ => panic!("x87gen: jump-table index out of its bound at %#x") };' % (reg, arms, a)], True
        if mn == 'jmp':
            return ['pc = %s;' % hx(ops[0].val)], True
        if mn in COND:
            return ['pc = if %s { %s } else { %s };' % (COND[mn], hx(ops[0].val), hx(nxt))], True
        if mn == 'call' and ops[0].kind == 'mem':
            name, row = self.import_slot(i)
            if row['mode'] == 'panic':
                self.limits.append('%#x: import %s called (declared unreachable on modelled paths)' % (a, name))
                return ['panic!("x87gen: %#x calls the import %s (declared: not modelled)");' % (a, name)], True
            n = row['args']
            args = ', '.join('m.rd32(m.r[4].wrapping_add(%d))' % (4 * k) for k in range(n))
            return ['{ let args: [u32; %d] = [%s]; env.import("%s", &args); m.r[0] = %s; m.r[4] = m.r[4].wrapping_add(%d); }' % (
                n, args, name, hx(row['ret'] & 0xffffffff) + 'u32', 4 * n), 'pc = %s;' % hx(nxt)], True
        if mn in ('call', 'jmp') and ops[0].kind != 'imm':
            raise GenError('%#x: indirect %s %s is not supported' % (a, mn, i.ops[0]))
        if mn == 'call':
            tg = ops[0].val
            if tg in self.t.roles:
                return [ROLES[self.t.roles[tg]], 'pc = %s;' % hx(nxt)], True
            return ['m.push32(%s); pc = %s;' % (hx(nxt), hx(tg))], True
        raise GenError('%#x: instruction %s %s is not supported' % (a, mn, ','.join(i.ops)))

    # ---- x87
    def opcode(self, i):
        b = i.raw
        k = 0
        while k < len(b) and b[k] in (0x9b,):   # fwait before fstsw / fstcw / fsave
            k += 1
        if k < len(b) and b[k] in (0x66, 0x67, 0xf2, 0xf3, 0x2e, 0x36, 0x3e, 0x26, 0x64, 0x65):
            if b[k] != 0x3e and b[k] != 0x36:
                raise GenError('%#x: prefixed x87 instruction' % i.addr)
            k += 1
        if k + 1 >= len(b):
            return 0x9b, 0   # fwait alone
        return b[k], b[k + 1]

    def fpu(self, i, ops, insns):
        """x87 instructions over the machine: every operation that can raise takes its status word in (m.ar / m.ldNN /
        m.stNN / m.fcom), so the sticky exception flags and C1 follow the original"""
        a, mn = i.addr, i.mn
        st = lambda k: 'm.st(%d)' % k
        cw = 'm.cwm()'
        op0, modrm = self.opcode(i)
        reg = (modrm >> 3) & 7
        # arithmetic and compares (D8 / DC / DE), decoded from the bytes
        if op0 in (0xd8, 0xdc, 0xde) and not (op0 == 0xde and modrm < 0xc0):
            pre = ''
            if modrm >= 0xc0:
                k = modrm & 7
                if op0 == 0xd8:
                    dst, x, y = 0, st(0), st(k)
                    if reg in (5, 7):
                        x, y = y, x
                    pop = 0
                else:
                    if op0 == 0xde and modrm == 0xd9:   # fcompp
                        return ['m.fcom(%s, %s); m.pop(); m.pop();' % (st(0), st(1))]
                    dst, x, y = k, st(k), st(0)
                    if reg in (4, 6):                   # DC/DE E0+i, F0+i: ST(i) = ST0 op ST(i)
                        x, y = y, x
                    pop = op0 == 0xde
                    if reg in (2, 3):
                        raise GenError('%#x: alias compare form' % a)
            else:
                if len(ops) != 1 or ops[0].kind != 'mem':
                    raise GenError('%#x: x87 memory form not understood' % a)
                bits = 32 if op0 == 0xd8 else 64
                if ops[0].bits not in (None, bits):
                    raise GenError('%#x: operand size disagrees with the opcode' % a)
                pre = 'let mo = %s; ' % self.fmem_load(ops[0], bits, a)
                dst, x, y, pop = 0, st(0), 'mo', 0
                if reg in (5, 7):
                    x, y = y, x
            if reg in (2, 3):
                lines = ['{ %sm.fcom(%s, %s); }' % (pre, x, y)]
                if reg == 3:
                    lines.append('m.pop();')
                return lines
            f = {0: 'add', 1: 'mul', 4: 'sub', 5: 'sub', 6: 'div', 7: 'div'}[reg]
            lines = ['{ %slet r = %s.%s_sw(%s, %s); let v = m.ar(r); m.set_st(%d, v); }' % (pre, x, f, y, cw, dst)]
            if pop:
                lines.append('m.pop();')
            return lines
        if op0 == 0xde and modrm < 0xc0 or op0 == 0xda and modrm < 0xc0:
            raise GenError('%#x: integer-operand x87 arithmetic (%s) is not supported' % (a, mn))
        if mn in ('fucom', 'fucomp', 'fucompp'):
            k = ops[0].i if ops else 1
            lines = ['m.fucom(%s, %s);' % (st(0), st(k))]
            lines += ['m.pop();'] * {'fucom': 0, 'fucomp': 1, 'fucompp': 2}[mn]
            return lines
        if mn == 'fld':
            o = ops[0]
            if o.kind == 'st':
                return ['{ let v = %s; m.push(v); }' % st(o.i)]
            if o.kind != 'mem' or o.bits not in (32, 64, 80):
                raise GenError('%#x: fld form' % a)
            return ['{ let v = %s; m.push(v); }' % self.fmem_load(o, o.bits, a)]
        if mn == 'fild':
            o = ops[0]
            if o.kind != 'mem' or o.bits != 32:
                raise GenError('%#x: fild form (m32 only)' % a)
            return ['{ let x = %s; let v = m.ldi32(x); m.push(v); }' % self.rd(o, 32, a)]
        if mn in ('fst', 'fstp', 'fist', 'fistp'):
            o = ops[0]; pop = ['m.pop();'] if mn.endswith('p') else []
            if o.kind == 'st' and mn in ('fst', 'fstp'):
                return ['{ let v = %s; m.set_st(%d, v); m.c1 = false; }' % (st(0), o.i)] + pop
            if o.kind != 'mem':
                raise GenError('%#x: %s form' % (a, mn))
            if mn.startswith('fist'):
                if o.bits not in (16, 32):
                    raise GenError('%#x: %s size' % (a, mn))
                return ['{ let x = %s; let v = m.sti%d(x); %s }' % (st(0), o.bits, self.wr(o, o.bits, 'v', a))] + pop
            if o.bits == 32:
                s = '{ let x = %s; let v = m.st32(x); %s }' % (st(0), self.wr(o, 32, 'v', a))
            elif o.bits == 64:
                if o.absolute:
                    s = '{ let x = %s; let v = m.st64(x); %s }' % (st(0), self.wr(o, 64, 'v', a).replace('(v) as u128', 'v as u128'))
                else:
                    s = '{ let x = %s; let v = m.st64(x); let a = %s; m.wr64(a, v); }' % (st(0), self.addr(o))
            elif o.bits == 80 and mn == 'fstp':
                if o.absolute:
                    raise GenError('%#x: fstp m80 to an absolute address' % a)
                s = '{ let v = %s; let a = %s; m.wr80(a, v); m.c1 = false; }' % (st(0), self.addr(o))
            else:
                raise GenError('%#x: %s size' % (a, mn))
            return [s] + pop
        if mn == 'fxch':
            return ['m.fxch(%d);' % (ops[0].i if ops else 1)]
        K = {'fld1': 'one', 'fldz': 'zero', 'fldpi': 'pi', 'fldl2e': 'l2e', 'fldl2t': 'l2t', 'fldlg2': 'lg2', 'fldln2': 'ln2'}
        if mn in K:
            return ['m.push(X80::%s());' % K[mn]]
        U = {'fchs': 'fchs', 'fabs': 'fabs', 'fsqrt': 'sqrt', 'frndint': 'frndint', 'f2xm1': 'f2xm1', 'fsin': 'fsin', 'fcos': 'fcos'}
        if mn in U:
            return ['{ let r = %s.%s_sw(%s); let v = m.ar(r); m.set_st(0, v); }' % (st(0), U[mn], cw)]
        if mn == 'fscale':
            return ['{ let r = %s.fscale_sw(%s, %s); let v = m.ar(r); m.set_st(0, v); }' % (st(0), st(1), cw)]
        if mn == 'fpatan':
            return ['{ let r = X80::fpatan_sw(%s, %s, %s); let v = m.ar(r); m.pop(); m.set_st(0, v); }' % (st(1), st(0), cw)]
        if mn == 'fyl2x':
            return ['{ let r = X80::fyl2x_sw(%s, %s, %s); let v = m.ar(r); m.pop(); m.set_st(0, v); }' % (st(1), st(0), cw)]
        if mn == 'ftst':
            return ['m.fcom(%s, X80::zero());' % st(0)]
        if mn == 'fxam':
            return ['m.fxam();']
        if mn in ('fstsw', 'fnstsw'):
            o = ops[0]
            if o.kind == 'reg' and o.reg == 0 and o.bits == 16:
                return ['{ let v = m.fnstsw(); m.set16(0, v); }']
            if o.kind == 'mem' and not o.absolute:
                return ['{ let v = m.fnstsw(); let a = %s; m.wr16(a, v); }' % self.addr(o)]
            raise GenError('%#x: %s form' % (a, mn))
        if mn in ('fstcw', 'fnstcw'):
            o = ops[0]
            if o.kind != 'mem' or o.absolute:
                raise GenError('%#x: %s form' % (a, mn))
            return ['{ let v = m.cw as u32; let a = %s; m.wr16(a, v); }' % self.addr(o)]
        if mn == 'fldcw':
            o = ops[0]
            if o.kind != 'mem':
                raise GenError('%#x: fldcw form' % a)
            return ['{ m.cw = %s as u16; m.flags(0); }' % self.rd(o, 16, a)]
        if mn in ('fsave', 'fnsave', 'frstor'):
            o = ops[0]
            if o.kind != 'mem' or o.absolute:
                raise GenError('%#x: %s form' % (a, mn))
            return ['{ let a = %s; m.%s(a); }' % (self.addr(o), 'frstor' if mn == 'frstor' else 'fsave')]
        if mn in ('fnclex', 'fclex'):
            return ['m.fnclex();']
        if mn in ('fwait', 'wait'):
            return []   # a pending unmasked exception already panicked at the operation that raised it
        raise GenError('%#x: x87 instruction %s %s is not supported' % (a, mn, ','.join(i.ops)))


def exe_label(path):
    """The exe's file name for the generated header: the last part of a POSIX or a Windows path (the module must be the
    same bytes on every OS)."""
    return re.split(r'[\\/]', path)[-1]


def emit(pe, table, results, crate, exe_name, coverage=False):
    out = []
    w = out.append
    w('// Generated by a2m-x87 tools/translate/x87gen.py from %s: x87 helper routines translated instruction by' % exe_name)
    w('// instruction over a2m_x87::machine. Player-side output (embeds data of the executable): do not commit, do not edit.')
    w('#![allow(unused_variables, unused_mut, unused_braces, unused_parens, unreachable_code, clippy::all)]')
    w('use %s::machine::{env_read, env_write, roles, Env, X87Machine, RET_SENTINEL};' % crate)
    w('use %s::{Cw, X80};' % crate)
    w('')
    for ent, (blocks, digest, n) in results:
        w('/// %s at %#x (%d instructions, sha256 %s): FPU-stack arguments %d (the last loaded is ST0), result in ST0.' % (
            ent['name'], ent['addr'], n, digest, ent['fpu_args']))
        w('pub fn %s(m: &mut X87Machine, env: &mut dyn Env) {' % ent['name'])
        w('    m.push32(RET_SENTINEL);')
        w('    let mut pc: u32 = %#x;' % ent['addr'])
        w('    loop {')
        w('        match pc {')
        for (L, body) in blocks:
            w('            %#x => {' % L)
            if coverage:
                w('                env.block(%#x);' % L)
            for line in body:
                w('                ' + line)
            w('            }')
        w('            RET_SENTINEL => return,')
        w('            _ => panic!("x87gen: no translated block at {pc:#x}"),')
        w('        }')
        w('    }')
        w('}')
        w('/// %s on a fresh machine: the arguments in load order, the control word; returns the machine at the return.' % ent['name'])
        w('pub fn %s_run(cw: Cw, env: &mut dyn Env, args: [X80; %d]) -> X87Machine {' % (ent['name'], ent['fpu_args']))
        w('    let mut m = X87Machine::new(cw);')
        w('    for v in args { m.push(v); }')
        w('    %s(&mut m, env);' % ent['name'])
        w('    m')
        w('}')
        w('')
    return '\n'.join(out) + '\n'


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('exe'); ap.add_argument('table'); ap.add_argument('-o', '--out', required=True)
    ap.add_argument('--crate', default='a2m_x87')
    ap.add_argument('--coverage', action='store_true', help='call Env::block at the start of every block (coverage runs)')
    args = ap.parse_args()
    try:
        pe = PE(args.exe); table = Table(args.table); dec = Decoder(pe); tr = Translator(pe, dec, table)
        results, bad = [], []
        for ent in table.entries:
            blocks, digest, n = tr.translate(ent)
            print('entry %s %#x: %d instructions, %d blocks, sha256=%s' % (ent['name'], ent['addr'], n, len(blocks), digest), file=sys.stderr)
            if ent['sha256'] and ent['sha256'] != digest:
                bad.append('%s: expected sha256 %s, the executable gives %s' % (ent['name'], ent['sha256'], digest))
            results.append((ent, (blocks, digest, n)))
        if bad:
            raise GenError('helper hash mismatch (a different executable or build?):\n  ' + '\n  '.join(bad))
        src = emit(pe, table, results, args.crate, exe_label(args.exe), args.coverage)
        # LF and UTF-8 on every OS: the generated module is compared byte for byte with a reference hash (a Windows build
        # wrote CRLF here, 2026-12-07)
        open(args.out, 'w', newline='\n', encoding='utf-8').write(src)
        for g in sorted(set(tr.global_reads), key=lambda x: (x[1], x[2], x[0])):
            print('runtime data %s: %#x at %#x' % g, file=sys.stderr)
        for n in sorted(set(tr.imports_reached)):
            print('import reached: %s (%s) at %#x' % n, file=sys.stderr)
        for l in tr.limits:
            print('runtime panic emitted: ' + l, file=sys.stderr)
    except GenError as e:
        print('x87gen: stopped: %s' % e, file=sys.stderr)
        sys.exit(2)


if __name__ == '__main__':
    main()
