"""objdump_compat.py: llvm-objdump -d -M intel output -> the GNU objdump format c2rs parses (option C: one pinned
disassembler on every OS, from the Rust toolchain's llvm-tools). Rules checked against GNU objdump over the whole
.text of the reference exe: all instructions of the generated functions equal except data bytes inside function ranges.
Hand-written tooling, 2026-11-27."""
import re
R8 = {'al','cl','dl','bl','ah','ch','dh','bh'}
R16 = {'ax','cx','dx','bx','sp','bp','si','di','es','cs','ss','ds','fs','gs'}
SHIFTS = {'shl','shr','sar','sal','rol','ror','rcl','rcr'}
STR = {'movs':2,'stos':1,'scas':1,'lods':1,'cmps':2,'ins':1,'outs':1}
SZ = {'b':'BYTE','w':'WORD','d':'DWORD'}
def _size(ops):
    m = re.search(r'\b(BYTE|WORD|DWORD|QWORD|TBYTE) PTR', ops)
    if m: return {'BYTE':8,'WORD':16}.get(m[1], 32)
    first = ops.split(',')[0]
    return 8 if first in R8 else 16 if first in R16 else 32
def _mem(x):
    s = x[1]
    s = re.sub(r'\b([1248])\*(e[a-z]{2})\b', r'\2*\1', s)                     # scale after the index register
    s = re.sub(r'^(e[a-z]{2})\+(e[a-z]{2})(?=$|[+-])', r'\1+\2*1', s)          # base + index: GNU prints *1
    return '[' + s + ']'
def _zero_disp8(raw):
    b = [int(x, 16) for x in raw.split()]
    i = 0
    while i < len(b) and b[i] in (0x66, 0x67, 0x2e, 0x3e, 0x26, 0x36, 0x64, 0x65, 0xf2, 0xf3, 0xf0): i += 1
    if i < len(b) and b[i] == 0x0f:
        i += 2 if i + 1 < len(b) and b[i + 1] in (0x38, 0x3a) else 1
    i += 1                                                                     # the opcode byte
    if i >= len(b): return False
    modrm = b[i]; i += 1
    mod, rm = modrm >> 6, modrm & 7
    sib_nobase = False
    if rm == 4 and mod != 3:
        if i >= len(b): return False
        sib_nobase = mod == 0 and (b[i] & 7) == 5
        i += 1                                                                 # SIB
    n = 1 if mod == 1 else 4 if mod == 2 or sib_nobase else 0
    return n > 0 and i + n <= len(b) and all(x == 0 for x in b[i:i + n])

def gnu_style(ins, raw=''):
    ins = re.sub(r' <[^>]*>$', '', ins.rstrip())
    m = re.match(r'^(\S+)(?:\s+(.*))?$', ins)
    if not m: return ins
    mn, ops = m[1], m[2]
    if mn in ('rep', 'repne', 'repe', 'lock') and ops:
        inner = gnu_style(ops, raw).split(None, 1)
        return ' '.join([{'repne': 'repnz'}.get(mn, mn)] + inner)
    if mn == 'wait': return 'fwait'
    if ops is None: return mn
    ops = re.sub(r'\b(byte|word|dword|qword|tbyte|xword) ptr\b', lambda x: {'xword':'TBYTE'}.get(x[1], x[1].upper()) + ' PTR', ops)
    ops = ops.replace(' + ', '+').replace(' - ', '-').replace(', ', ',').replace(' * ', '*')
    ops = re.sub(r'\[([^\]]*)\]', _mem, ops)
    ops = re.sub(r'(?<![:\w])\[-0x([0-9a-f]+)\]', lambda x: 'ds:' + hex((1 << 32) - int(x[1], 16)), ops)
    ops = re.sub(r'(?<![:\w])\[(0x[0-9a-f]+)\]', r'ds:\1', ops)
    ops = re.sub(r'\b([cdefgs]s):\[(0x[0-9a-f]+)\]', r'\1:\2', ops)                  # segment-absolute memory
    if _zero_disp8(raw):                                                       # mod=01 disp8 0: GNU prints +0x0
        ops = re.sub(r'\[((?:(?!0x)[^\]])*)\]', r'[\1+0x0]', ops, count=1)
    b = raw.split()
    while b and b[0] in ('66', '2e', '3e', '26', '36', '64', '65', 'f2', 'f3'): b = b[1:]
    if b and b[0] in ('a0', 'a1', 'a2', 'a3'):                                  # moffs: GNU prints no size
        ops = re.sub(r'(BYTE|WORD|DWORD) PTR ([cdefgs]s:0x)', r'\2', ops)
    bits = _size(ops)
    ops = re.sub(r'(?<![\w+\-\[*])-0x([0-9a-f]+)\b', lambda x: hex((1 << bits) - int(x[1], 16)), ops)
    base = mn[:-1] if mn[:-1] in STR and mn[-1] in SZ else None
    if base:                                                                   # string instructions: GNU's operand form
        mn = base
        ops = re.sub(r'(?<![:\w])\[(esi|edi)\]', lambda x: ('ds:' if x[1] == 'esi' else 'es:') + '[' + x[1] + ']', ops)
    if mn == 'xchg' and re.fullmatch(r'[a-z]{2,3},[a-z]{2,3}', ops):          # register pair: GNU's order
        ops = ','.join(reversed(ops.split(',')))
    if mn in SHIFTS and ',' not in ops:
        ops += ',1'
    return '%-6s %s' % (mn, ops)

FN = {'fnstsw': 'fstsw', 'fnstcw': 'fstcw', 'fnsave': 'fsave', 'fnclex': 'fclex', 'fninit': 'finit', 'fnstenv': 'fstenv'}

def gnu_text(text):
    """A whole llvm-objdump -d -M intel listing -> GNU objdump's instruction lines (addr:\tbytes\tinstruction)."""
    rows = []
    for ln in text.split('\n'):
        m = re.match(r'^\s*([0-9a-f]+): ((?:[0-9a-f]{2} ?)+)\s*\t(.*)$', ln)
        if not m:
            continue
        a, raw, ins = m[1], m[2].strip(), m[3]
        mn = ins.split('\t')[0].split(' ')[0]
        if rows and rows[-1][2] == 'fwait' and mn in FN:                           # GNU: one instruction
            pa, praw, _ = rows.pop()
            g = gnu_style(ins, raw).split(None, 1)
            rows.append((pa, praw + ' ' + raw, '%-6s %s' % (FN[mn], g[1]) if len(g) > 1 else FN[mn]))
            continue
        rows.append((a, raw, gnu_style(ins, raw)))
    out = []
    for a, raw, ins in rows:                                     # GNU wraps the bytes at 7 per line (continuation lines)
        b = raw.split()
        out.append('%8s:\t%-21s\t%s\n' % (a, ' '.join(b[:7]) + ' ', ins))
        for k in range(7, len(b), 7):
            out.append('%8x:\t%s \n' % (int(a, 16) + k, ' '.join(b[k:k + 7])))
    return ''.join(out)
