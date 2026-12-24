#!/usr/bin/env python3
"""c2rs.py - mechanical translator from Ghidra's C decompile dialect to Rust over `Mem` (reNowhere step 4 tooling;
coordinator decision (a), 2026-11-17). Hand-written tooling, not port code.

Usage: c2rs.py <func.c> [options] > out.rs
  --name RUSTNAME            name of the generated fn (default f_<addr>)
  --global NAME=TYPE         C type of a global as THIS function's decompile treats it (e.g. 0x4efac0='short *');
                             default: `int` (a 32-bit value; pointers held as ints)
  --calls FILE               call table (Python dict literal): 'FUN_x': ('rust template with {0},{1}..', [param ctypes],
                             'return ctype' or None)
  --scratch BASE             address of the scratch block for locals whose address is taken (default SCRATCH const)
  --signature 'ctype,ctype'  override parameter C types (default: as declared)
  --x87-ext 1                float10 values as a2m_x87::X80 under the port's control word crate::x87::CW (see the
                             --x87-ext block above Gen); default off

Semantics (C on 32-bit x86, as MSVC 6 compiled it):
- integer promotion: char/short/byte/ushort operands become int (sign- or zero-extended) before arithmetic;
- usual arithmetic conversions: if either operand is a 32-bit unsigned, both are unsigned;
- + - * wrap; / and % truncate toward zero (division by 0 gives 0: the original would trap - not modelled);
- << masks the count to 5 bits (x86); >> is arithmetic on int, logical on uint;
- comparison and logical operators give int 0/1; conversion to a narrower type truncates;
- pointer + n scales n by the pointee size; *(T *)E reads/writes memory of type T at address E;
- Ghidra subpieces x._O_L_ select L bytes at byte offset O; CONCATnm builds a value from parts.
Control flow is translated 1:1 (if/while/do/for/break/continue/return); gotos are rejected (remove them in the input
first). Extensions in the input: a loop may carry a label `'name: do {` / `'name: while` and `break 'name;`.
"""
import re, sys, ast, struct, hashlib, copy
# the decompile's dec2 (RENOWHERE_DECOMP: build_game.py keeps the decompile in its cache)
import os as _os
DEC2 = _os.path.join(_os.environ.get('RENOWHERE_DECOMP', '../decomp'), 'dec2')
sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))   # the embeddable Python adds no script folder (N150 rc0 2026-12-19: ModuleNotFoundError genio)
import genio   # path labels, LF output (tools/genio.py)
sys.stdout.reconfigure(newline='\n', encoding='utf-8')   # LF output on every OS (Windows translates to CRLF)

VERSION = 'c2rs 0.1'

# ---------------- types ----------------
class T:
    """a C type: kind 'int' (size, signed), 'ptr' (to T), 'void', 'bool' (C int 0/1 from a comparison)"""
    def __init__(s, kind, size=4, signed=True, to=None):
        s.kind, s.size, s.signed, s.to = kind, size, signed, to
    def __repr__(s):
        return {'int': lambda: ('i' if s.signed else 'u') + str(8 * s.size), 'ptr': lambda: '*' + repr(s.to),
                'void': lambda: 'void', 'bool': lambda: 'bool', 'float': lambda: 'f' + str(8 * s.size)}[s.kind]()
    def rust(s):
        # C float / double values are computed as f64 (x87 at 53-bit precision, control word 0x027f, STATE_CAPTURE.md);
        # rounding to f32 happens only when a float is stored to memory (read_lv / write_lv)
        if s.kind == 'float': return 'a2m_x87::X80' if s.size == 10 else 'f64'   # size 10: float10 under --x87-ext
        if s.kind == 'ptr': return 'u32'
        if s.kind == 'bool': return 'bool'
        if s.kind == 'void': return '()'
        return ('i' if s.signed else 'u') + str(8 * s.size)
    def is_int(s): return s.kind in ('int', 'bool')
    def elem_size(s): return 1 if s.to is None or s.to.kind == 'void' else (4 if s.to.kind == 'ptr' else s.to.size)

I32, U32, I16, U16, I8, U8 = T('int', 4, True), T('int', 4, False), T('int', 2, True), T('int', 2, False), T('int', 1, True), T('int', 1, False)
BOOL, VOID = T('bool'), T('void')
BASE = {'size_t': U32, 'LANGID': U16, 'int': I32, 'uint': U32, 'long': I32, 'ulong': U32, 'DWORD': U32, 'undefined4': U32, 'short': I16, 'ushort': U16,
        'undefined2': U16, 'char': I8, 'byte': U8, 'uchar': U8, 'undefined1': U8, 'undefined': U8, 'bool': U8, 'BOOL': I32,
        'void': VOID, 'code': VOID, 'int3': I32, 'uint3': U32,
        'undefined3': U32, 'undefined8': T('int', 8, False),   # 8 raw bytes; doubles in a given function via --localtypes
        'longlong': T('int', 8, True), 'ulonglong': T('int', 8, False),
        'float': T('float', 4), 'double': T('float', 8), 'float10': T('float', 8),
        # Win32 typedefs (2026-11-24, the level loader 0x42e7a0 and its closure); handles are opaque 32-bit values
        'CHAR': I8, 'UCHAR': U8, 'BYTE': U8, 'WORD': U16, 'UINT': U32, 'ULONG': U32, 'LONG': I32, 'INT': I32,
        'HANDLE': U32, 'HWND': U32, 'HMODULE': U32, 'HINSTANCE': U32, 'HDC': U32, 'HFILE': I32, 'LPARAM': I32,
        'WPARAM': U32, 'LRESULT': I32, 'SIZE_T': U32}
BASE['LPSTR'] = T('ptr', to=I8); BASE['LPCSTR'] = T('ptr', to=I8); BASE['LPVOID'] = T('ptr', to=VOID)


def disasm(exe, start, stop):
    """objdump -d -M intel of [start, stop) in GNU objdump's format. C2RS_OBJDUMP names the tool (default objdump); an
    llvm-objdump is normalised to GNU's format (tools/objdump_compat.py)."""
    import os, subprocess
    tool = os.environ.get('C2RS_OBJDUMP', 'objdump')
    out = subprocess.run([tool, '-d', '-M', 'intel', '--start-address=0x%x' % start, '--stop-address=0x%x' % stop, exe],
                         capture_output=True, text=True, check=True).stdout
    if 'llvm' in os.path.basename(tool).lower():
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))   # the embeddable Python adds no script folder
        import objdump_compat
        out = objdump_compat.gnu_text(out)
    return out

def fn_disasm(exe, func_addr, dec_dir):
    """disasm of one function: from its entry to the next function of the decompile. C2RS_ADDRMAP = an edition name
    (tools/edition.py): the decompile has US addresses, the exe that edition's; the range is the edition's (only data
    operands are read from the listing, and data addresses are the same in every edition)."""
    import os, glob
    starts = sorted(int(os.path.basename(f)[:8], 16) for f in glob.glob(dec_dir + '/*.c') if re.match(r'[0-9a-f]{8}\.c$', os.path.basename(f)))
    ed = os.environ.get('C2RS_ADDRMAP')
    if ed:
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import edition
        m = _EDMAP.setdefault(ed, edition.AddrMap(ed))
        nu = min([a for a in starts if a > func_addr] or [func_addr + 0x4000])
        s, e = m.us2ed(func_addr), m.us2ed(nu)
        if e is not None and e - s == nu - func_addr:
            return disasm(exe, s, e)   # the same bytes as the US range (code the editions share): the same listing
        starts = sorted(x for x in (m.us2ed(a) for a in starts) if x is not None)
        func_addr = s
    nxt = min([a for a in starts if a > func_addr] or [func_addr + 0x4000])
    return disasm(exe, func_addr, nxt)

_EDMAP = {}


def parse_ctype(s):
    s = s.strip(); stars = s.count('*'); base = s.replace('*', '').strip()
    t = BASE.get(base)
    if t is None: raise SyntaxError('unknown C type ' + s)
    for _ in range(stars): t = T('ptr', to=t)
    return t

# ---------------- lexer ----------------
TOK = re.compile(r"""\s*(?:
  (?P<cmt>/\*.*?\*/|//[^\n]*) |
  (?P<fnum>\d+\.\d*(?:[eE][-+]?\d+)?|\d+[eE][-+]?\d+) |
  (?P<num>0x[0-9a-fA-F]+[uUlL]*|\d+[uUlL]*) |
  (?P<chr>'(?:\\x[0-9a-fA-F]+|\\.|[^'\\])') |
  (?P<lbl>'[A-Za-z_]\w*) |
  (?P<id>[A-Za-z_]\w*) |
  (?P<op><<=|>>=|->|\+\+|--|<<|>>|<=|>=|==|!=|&&|\|\||\+=|-=|\*=|/=|%=|&=|\|=|\^=|[-+*/%&|^~!<>=?:;,.(){}\[\]])
)""", re.S | re.X)

REL_OPS = ('<', '>', '<=', '>=', '==', '!=')


class GlobalTok(str):
    """a `DAT_x` / `_DAT_x` token with its position `site` = (address, physical line, rank among the tokens of that
    global on the line): the key of its site facts v6 width row (--width-facts)"""
    site = None


class SiteReject(SyntaxError):
    """--site-facts: the function is rejected; `reason` is one of the spec's reasons (SITE-FACTS.md, rule 8)"""
    def __init__(s, reason, msg):
        SyntaxError.__init__(s, 'site facts (%s): %s' % (reason, msg)); s.reason = reason


class RelOp(str):
    """a relational operator of the parsed source with its ordinal among the source's relational operators (`idx`; None
    for code c2rs builds itself): compares and formats as the plain operator"""
    idx = None


def rel_ops(tk):
    """the relational operators of a token list, in source order"""
    return [v for k, v, _ in tk if k == 'op' and v in REL_OPS]


def nan_classes(tk):
    """per relational operator of a decompile made with the NaN terms kept (tools/ghidra/NanDecomp.java), in source
    order: 'T' when Ghidra guards it as `NAN(a) || NAN(b) || a op b` (the x87 compare is true on an unordered result),
    'F' for `!NAN(a) && !NAN(b) && a op b` (false on NaN), None for an operator with no NaN terms (not a float compare).
    Read from the clause right before the operator's left operand, never by parsing (review 2026-11-30 D2, advisor)."""
    out = []
    stops = {'||', '&&', '|', '^', '&', '?', ':', '=', ',', ';', '{', '}'} | set(REL_OPS)
    for i, (k, v, _) in enumerate(tk):
        if not (k == 'op' and v in REL_OPS):
            continue
        j, depth = i - 1, 0
        while j >= 0:                                   # back over the left operand
            kj, vj = tk[j][0], tk[j][1]
            if kj == 'op' and vj in (')', ']'): depth += 1
            elif kj == 'op' and vj in ('(', '['):
                if depth == 0: break
                depth -= 1
            elif depth == 0 and kj == 'op' and vj in stops: break
            j -= 1
        cls = None
        if j >= 0 and tk[j][0] == 'op' and tk[j][1] in ('||', '&&'):
            e, depth = j - 1, 0                         # the clause before that || / &&
            while e >= 0:
                ke, ve = tk[e][0], tk[e][1]
                if ke == 'op' and ve in (')', ']'): depth += 1
                elif ke == 'op' and ve in ('(', '['):
                    if depth == 0: break
                    depth -= 1
                elif depth == 0 and ke == 'op' and ve in stops: break
                e -= 1
            clause = tk[e + 1:j]
            nans = [q for q in range(len(clause)) if clause[q][0] == 'id' and clause[q][1] == 'NAN']
            if nans:
                neg = [q > 0 and clause[q - 1][1] == '!' for q in nans]
                if tk[j][1] == '||' and not any(neg): cls = 'T'
                elif tk[j][1] == '&&' and all(neg): cls = 'F'
                else: cls = '?'
        out.append(cls)
    return out


def lex(src):
    # Ghidra copies a string constant into local char arrays as dword pieces: `<local> = (char  [4])<string>._4_4_;`
    # (2026-11-24): the same as Ghidra's own piece store `<local>._0_4_ = <string>._4_4_;`
    src = re.sub(r'(\w+) = \(char\s*\[(\d+)\]\)(\w+)\._(\d+)_(\d+)_;', lambda m: '%s._0_%s_ = %s._%s_%s_;' % (m.group(1), m.group(5), m.group(3), m.group(4), m.group(5)) if m.group(2) == m.group(5) else m.group(0), src)
    out, i = [], 0
    line_at = lambda pos: src.count('\n', 0, pos) + 1
    while i < len(src):
        m = TOK.match(src, i)
        if not m or m.end() == i:
            if src[i:].strip() == '': break
            raise SyntaxError('lex error at ' + repr(src[i:i + 40]))
        i = m.end()
        k = m.lastgroup
        if k == 'cmt': continue
        v = m.group(k)
        # Ghidra calling-convention keywords (2026-11-24: forced cdecl signatures print `void __cdecl FUN_x(void)`)
        if k == 'id' and v in ('__cdecl', '__stdcall', '__fastcall', '__thiscall'): continue
        ln = line_at(m.start(k))
        if k == 'num': out.append(('num', int(v.rstrip('uUlL'), 0), ln))
        elif k == 'fnum': out.append(('fnum', float(v), ln))
        elif k == 'chr':
            b = v[1:-1]
            n = int(b[2:], 16) if b.startswith('\\x') else {'\\0': 0, '\\a': 7, '\\b': 8, '\\f': 12, '\\v': 11, '\\n': 10, '\\t': 9, '\\r': 13, '\\"': 34, "\\'": 39, '\\\\': 92}.get(b, None)
            out.append(('num', n if n is not None else ord(b), ln))
        else: out.append((k, v, ln))
    out.append(('eof', None, 0))
    return out

# ---------------- parser (C subset as Ghidra prints it) ----------------
TYPEWORDS = set(BASE) | {'unsigned', 'signed'}

class P:
    def __init__(s, toks):
        s.t, s.i = toks, 0
        s.relord = {}                                   # token index -> ordinal of a relational operator (NaN classes)
        for n, (k, v, _) in enumerate(toks):
            if k == 'op' and v in REL_OPS: s.relord[n] = len(s.relord)
        s.gsite, per = {}, {}                            # token index -> (address, line, rank among that global's tokens of the line) (v6 width)
        for n, (k, v, ln) in enumerate(toks):
            mg = re.fullmatch(r'_?DAT_([0-9a-f]{8})', v) if k == 'id' else None
            if mg: a = int(mg.group(1), 16); s.gsite[n] = (a, ln, per.get((ln, a), 0)); per[(ln, a)] = per.get((ln, a), 0) + 1
    def peek(s, k=0): return s.t[s.i + k]
    def nx(s): x = s.t[s.i]; s.i += 1; return x
    def eat(s, v):
        x = s.nx()
        if x[1] != v: raise SyntaxError('expected %r got %r near %r' % (v, x, s.t[s.i - 5:s.i + 5]))
    def at(s, v): return s.peek()[1] == v

    def is_type_start(s, k=0):
        x = s.peek(k)
        return x[0] == 'id' and x[1] in TYPEWORDS

    def ctype(s):
        name = s.nx()[1]; stars = 0
        while s.at('*'): s.nx(); stars += 1
        return parse_ctype(name + '*' * stars)

    def func(s):
        rt = s.ctype(); name = s.nx()[1]; s.eat('(')
        params = []
        while not s.at(')'):
            if s.at('void') and s.peek(1)[1] == ')': s.nx(); break
            pt = s.ctype(); pn = s.nx()[1]; params.append((pn, pt))
            if s.at(','): s.nx()
        s.eat(')'); s.eat('{')
        decls = []
        while s.is_type_start() and s.peek(1)[0] in ('id', 'op') and not s.peek(1)[1] in ('(',):
            # declaration: type [*]name [ [n] ];
            save = s.i
            try:
                t = s.ctype(); n = s.nx()
                if n[0] != 'id': s.i = save; break
                arr = None
                if s.at('['): s.nx(); arr = s.nx()[1]; s.eat(']')
                s.eat(';'); decls.append((n[1], t, arr))
            except SyntaxError:
                s.i = save; break
        body = []
        while not s.at('}'): body.append(s.stmt())
        s.eat('}')
        return name, rt, params, decls, body

    def block(s):
        if s.at('{'):
            s.nx(); b = []
            while not s.at('}'): b.append(s.stmt())
            s.nx(); return b
        return [s.stmt()]

    def stmt(s):
        x = s.peek()
        label = None
        if x[0] == 'lbl' and s.peek(1)[1] == ':':
            label = x[1]; s.nx(); s.nx(); x = s.peek()
        if x[0] == 'id' and s.peek(1)[1] == ':' and x[1] not in ('default', 'case'):
            s.nx(); s.nx(); return ('label', x[1])       # resolved by forward_gotos() or rejected
        v = x[1]
        if v == '{' and label: return ('lblock', label, s.block())   # input extension: 'name: { ... }
        if v == '{': return ('block', s.block())
        if v == ';': s.nx(); return ('block', [])
        if v == 'if':
            ln = x[2]
            s.nx(); s.eat('('); c = s.expr(); s.eat(')'); a = s.block(); b = None
            if s.at('else'): s.nx(); b = s.block()
            return ('if', c, a, b, ln)
        if v == 'while':
            s.nx(); s.eat('('); c = s.expr(); s.eat(')'); return ('while', c, s.block(), label)
        if v == 'do':
            s.nx(); b = s.block(); s.eat('while'); s.eat('('); c = s.expr(); s.eat(')'); s.eat(';')
            return ('do', b, c, label)
        if v == 'for':
            s.nx(); s.eat('(')
            i = None if s.at(';') else s.expr(); s.eat(';')
            c = None if s.at(';') else s.expr(); s.eat(';')
            st = None if s.at(')') else s.expr(); s.eat(')')
            return ('for', i, c, st, s.block(), label)
        if v == 'return':
            ln = x[2]
            s.nx(); e = None if s.at(';') else s.expr(); s.eat(';'); return ('return', e, ln)
        if v == 'break':
            s.nx(); l = s.nx()[1] if s.peek()[0] == 'lbl' else None; s.eat(';'); return ('break', l)
        if v == 'continue': s.nx(); s.eat(';'); return ('continue',)
        if v == 'goto':
            s.nx(); n = s.nx()[1]; s.eat(';'); return ('goto', n)
        if v == 'switch':
            # ('switch', value, [(labels, stmts)], label); labels: case expressions or 'default', in source order
            s.nx(); s.eat('('); c = s.expr(); s.eat(')'); s.eat('{')
            arms = []
            while not s.at('}'):
                labels = []
                while s.at('case') or s.at('default'):
                    if s.at('case'): s.nx(); labels.append(s.cond()); s.eat(':')
                    else: s.nx(); s.eat(':'); labels.append('default')
                if not labels: raise SyntaxError('switch: statement before the first case')
                body = []
                while not (s.at('case') or s.at('default') or s.at('}')): body.append(s.stmt())
                arms.append((labels, body))
            s.nx()
            return ('switch', c, arms, label)
        ln = x[2]
        e = s.expr(); s.eat(';'); return ('expr', e, ln)

    # expressions: precedence climbing
    BIN = [['||'], ['&&'], ['|'], ['^'], ['&'], ['==', '!='], ['<', '>', '<=', '>='], ['<<', '>>'], ['+', '-'], ['*', '/', '%']]
    ASG = {'=', '+=', '-=', '*=', '/=', '%=', '&=', '|=', '^=', '<<=', '>>='}

    def expr(s):
        e = s.assign()
        while s.at(','): s.nx(); e = ('comma', e, s.assign())
        return e

    def assign(s):
        l = s.cond()
        if s.peek()[0] == 'op' and s.peek()[1] in s.ASG:
            op = s.nx()[1]; r = s.assign(); return ('asg', op, l, r)
        return l

    def cond(s):
        c = s.binary(0)
        if s.at('?'):
            s.nx(); a = s.expr(); s.eat(':'); b = s.cond(); return ('?:', c, a, b)
        return c

    def binary(s, lvl):
        if lvl == len(s.BIN): return s.unary()
        l = s.binary(lvl + 1)
        while s.peek()[0] == 'op' and s.peek()[1] in s.BIN[lvl]:
            op = s.nx()[1]
            if op in REL_OPS:
                op = RelOp(op); op.idx = s.relord.get(s.i - 1)
            r = s.binary(lvl + 1); l = ('bin', op, l, r)
        return l

    def unary(s):
        x = s.peek()
        if x[1] == '(' and s.is_type_start(1):
            # cast (type *)expr ; also `(code *)` function pointer casts are rejected later
            ln, k0 = x[2], s.i
            s.nx(); t = s.ctype(); s.eat(')')
            if t.kind == 'float':   # a float cast's own copy of its type carries the line and token index of its `(` (the
                # tree passes rebuild the tuples; float types are compared by kind and size only): --narrow-report
                t = T('float', t.size); t.pos = (ln, k0)
            return ('cast', t, s.unary())
        if x[0] == 'op' and x[1] in ('-', '!', '~', '*', '&'):
            s.nx(); return ('un', x[1], s.unary())
        if x[1] in ('++', '--'):
            s.nx(); return ('preinc', x[1], s.unary())
        if x[1] == 'sizeof': raise SyntaxError('sizeof not supported')
        return s.postfix(s.primary())

    def postfix(s, e):
        while True:
            x = s.peek()
            if x[1] == '[':
                s.nx(); i = s.expr(); s.eat(']'); e = ('idx', e, i)
            elif x[1] == '(':
                s.nx(); args = []
                while not s.at(')'):
                    args.append(s.assign())
                    if s.at(','): s.nx()
                s.eat(')'); e = ('call', e, args)
            elif x[1] == '.':
                s.nx(); f = s.nx()[1]; e = ('member', e, f)
            elif x[1] in ('++', '--'):
                s.nx(); e = ('postinc', x[1], e)
            else: return e

    def primary(s):
        x = s.nx()
        if x[0] == 'num': return ('num', x[1])
        if x[0] == 'fnum': return ('fnum', x[1])
        if x[0] == 'id':
            if s.i - 1 in s.gsite: g = GlobalTok(x[1]); g.site = s.gsite[s.i - 1]; return ('id', g)
            return ('id', x[1])
        if x[1] == '(':
            e = s.expr(); s.eat(')'); return e
        raise SyntaxError('unexpected %r' % (x,))

# ---------------- code generation ----------------
# ---------------- --x87-ext (opt-in, default off; a2m 2026-12-07, reNowhere finding 19) ----------------
# Ghidra's float10 is an x87 register value at 80 bits. Without the flag c2rs computes it as f64 (rounded at every step).
# With `--x87-ext 1` the function keeps its float10 values as a2m_x87::X80 and computes with them as the x87 does:
# - float10 values (locals, temporaries, casts to float10, results of calls whose call-table form returns float10) are X80;
# - + - * / with a float10 operand: X80 operations under the program's control word X87_CW (a constant the port defines,
#   e.g. 0x027f); the other operand is converted exactly first (fld m64 / m32, fild);
# - (float10) of a double / float / integer: exact (X80::from_f64 / from_i32);
# - a float10 value leaves the register rounded once, X80::to_f64 / to_f32 under X87_CW, where it is stored: a store to
#   memory, an assignment to a double / float variable, a double / float call parameter (a stack argument), a return.
# - an explicit (float) / (double) cast of a float10 is decided per site by the site check (DM 2026-12-07): it rounds
#   (to_f32 / to_f64) where the cast's p-code op is an fst / fstp m32 / m64 whose slot is read back (a store-and-reload),
#   and keeps the X80 where it is not (e.g. `(float)pow(..) * K` compiled as an fmul of the 80-bit ST0). (float) casts
#   are --narrow-casts sites (the same ordinals); (double) casts of a float10 are a second sequence, numbered the same
#   way, reported with --x87-cast-report and allowed with --x87-casts. narrowcheck.py --x87 makes both allow lists from
#   FloatCastSites rows (cast with reload, cast80). Without the function's list (--narrow-casts / --x87-casts, '' for
#   none) the translation stops at such a cast instead of guessing;
# - a compare with a float10 operand compares the exact 80-bit values (X80::fcmp; the NaN class as for f64 compares);
#   unary minus is fchs (exact);
# - a call-table row may carry a 4th element, its x87-ext form (template, parameter ctypes, return ctype), used instead of
#   the row when the flag is on: helpers that take their arguments on the x87 stack and return ST0 at 80 bits (fcos, fsin,
#   fpatan, CRT routines translated by x87gen.py) take and return float10. Rows without one are used as they are (a float10
#   argument to a double parameter is rounded: a stack argument is an fstp qword);
# - not supported (the translation stops): a float10 in memory, a float10 -> integer conversion, float10 operands of ?: .
# double / float arithmetic without a float10 operand stays f64 (exact under the 53-bit precision control for + - * / sqrt).
X87_CW = 'crate::x87::CW'
X87_T = 'a2m_x87::X80'
F80 = T('float', 10)


class Gen:
    def __init__(s, name, rt, params, decls, opts):
        s.rt = rt; s.opts = opts
        s.vars = {}                       # name -> T (Rust local)
        s.mem_locals = {}                 # name -> (address expr, T) for address-taken locals
        s.globals = opts['globals']; s.calls = opts['calls']
        s.params = params
        for pn, pt in params: s.vars[pn] = pt
        s.decls = decls
        s.tmp = 0
        s.arrays = set()                  # array locals: a bare use is their address (C array decay)

    # values are (rust_expr, T); T.kind 'bool' means a Rust bool
    def as_int(s, v):
        e, t = v
        if t.kind == 'bool': return ('((%s) as i32)' % e, I32)
        if t.kind == 'ptr': return (e, U32)
        return v

    def promote(s, v):
        e, t = s.as_int(v)
        if t.size < 4: return ('(%s as i32)' % e, I32)
        return (e, t)

    def conv(s, v, to):
        """value v converted to C type `to` (truncation / extension as C does)"""
        e, t = v
        if to.kind == 'bool': return s.truth(v)
        if t.kind == 'bool': e, t = '((%s) as i32)' % e, I32
        if (to.kind == 'float' and to.size == 10) or (t.kind == 'float' and t.size == 10): return s.x87_conv((e, t), to)
        if to.kind == 'float':
            if t.kind == 'float': return (e, to)             # stays in the x87 register: no rounding
            return ('((%s) as f64)' % e, to)                  # fild: exact for 32-bit integers
        if t.kind == 'float' and e.startswith('crate::gen::c_round(') and e.endswith(')') and to.kind != 'ptr' and to.rust() in ('i32', 'i16'):
            # (int)ROUND(x) / (short)ROUND(x) is an inline fistp dword / word: out of range or NaN -> integer indefinite
            return ('crate::gen::c_fist%s(%s)' % (to.rust()[1:], e[len('crate::gen::c_round('):-1]), to)
        if t.kind == 'float':                                 # float -> integer: __ftol / fistp (truncation)
            return ('(crate::gen::c_f2i(%s) as %s)' % (e, to.rust() if to.kind != 'ptr' else 'u32'), to)
        rt = to.rust() if to.kind != 'ptr' else 'u32'
        ft = t.rust() if t.kind != 'ptr' else 'u32'
        if rt == ft: return (e, to)
        return ('(%s as %s)' % (e, rt), to)

    def x87_conv(s, v, to):
        """conv() when either side is float10 (--x87-ext, see the block above Gen)"""
        e, t = v
        if to.kind == 'float' and to.size == 10:
            if t.kind == 'float' and t.size == 10: return (e, to)
            if t.kind == 'float': return ('%s::from_f64(%s)' % (X87_T, e), to)   # fld m64 / m32: exact
            if t.kind == 'int' and t.size == 4 and t.signed: return ('%s::from_i32(%s)' % (X87_T, e), to)   # fild m32
            if t.kind == 'int' and t.size < 8: return ('%s::from_f64((%s) as f64)' % (X87_T, e), to)   # fild of the widened value: exact
            raise SyntaxError('--x87-ext: (float10) of %r (%s) is not supported' % (t, e))
        if to.kind == 'float' and to.size == 8: return ('(%s).to_f64(%s)' % (e, X87_CW), to)   # fstp m64 (store rounding)
        if to.kind == 'float': return ('((%s).to_f32(%s) as f64)' % (e, X87_CW), to)          # fstp m32
        raise SyntaxError('--x87-ext: float10 to %r (%s) is not supported' % (to, e))

    def x87_cast(s, e, t, v):
        """an explicit (float) / (double) cast of a float10 (--x87-ext): the site check decides (see the block above Gen)"""
        seq, allow = ('narrow', '--narrow-casts') if t.size == 4 else ('x87c', '--x87-casts')
        if seq not in s.opts:
            raise SyntaxError('--x87-ext: (%s) of a float10 needs the site check: give %s (the allowed ordinals, or \'\' for none)'
                              % ('float' if t.size == 4 else 'double', allow))
        ids = s.__dict__.setdefault(seq + '_ids', {})
        k_site = ids.setdefault(id(e), len(ids))   # one ordinal sequence with the f64 narrowing casts (narrow_ids)
        fire = s.opts[seq] == 'all' or k_site in s.opts[seq]
        if k_site == len(ids) - 1 and k_site not in s.opts.setdefault(seq + '_seen', set()):
            s.opts[seq + '_seen'].add(k_site)
            s.opts.setdefault(seq + '_rows', []).append((k_site,) + getattr(t, 'pos', (0, 0)) + (int(fire),))
            s.opts.setdefault(seq + '_f80', set()).add(k_site)
        if not fire: return v   # no store-and-reload: the register keeps 80 bits
        return s.x87_conv(v, t)   # fst / fstp m32 / m64, then the reload

    def x87_bin(s, op, va, vb):
        """a binary operator with a float10 operand (--x87-ext): X80 operations, exact compares"""
        fa, fb = s.conv(va, F80)[0], s.conv(vb, F80)[0]
        if op in REL_OPS:
            cls = s.opts.get('nancls', {}).get(getattr(op, 'idx', None))
            if cls not in ('T', 'F'):
                raise SyntaxError('float compare %r (operator %s) has no x87 NaN class: give --nan, or a --nanclass override' % (op, getattr(op, 'idx', None)))
            return ('(%s).fcmp(%s, %d, %s)' % (fa, fb, REL_OPS.index(op), 'true' if cls == 'T' else 'false'), BOOL)
        if op in ('+', '-', '*', '/'):
            return ('(%s).%s(%s, %s)' % (fa, {'+': 'add', '-': 'sub', '*': 'mul', '/': 'div'}[op], fb, X87_CW), F80)
        raise SyntaxError('float10 operator ' + op)

    def truth(s, v):
        e, t = v
        if t.kind == 'bool': return (e, BOOL)
        if t.kind == 'float':   # an implicit x87 test of a float: no site seen yet; its NaN rule would need the asm (review D2)
            raise SyntaxError('float used as a truth value (%s): its x87 NaN result is not known; add an explicit compare' % e)
        return ('(%s != 0)' % e, BOOL)

    def arith_pair(s, a, b):
        a, b = s.promote(a), s.promote(b)
        if a[1].size == 8 or b[1].size == 8:     # 64-bit (longlong) arithmetic
            t = T('int', 8, a[1].signed and b[1].signed) if not (a[1].size == 8 and b[1].size == 8) else (
                T('int', 8, a[1].signed and b[1].signed))
            if a[1].size == 8 and b[1].size != 8: t = a[1]
            if b[1].size == 8 and a[1].size != 8: t = b[1]
            return s.conv(a, t), s.conv(b, t), t
        if not a[1].signed or not b[1].signed:
            return s.conv(a, U32), s.conv(b, U32), U32
        return a, b, I32

    def fconst(s, x):
        """The exact value of a float literal: 0.0 / 1.0 (fldz / fld1) as written; otherwise the float constant of
        this function's asm (f32 / f64 operands in the exe's data) closest to the printed digits."""
        if x in (0.0, 1.0): return x
        if abs(x - 3.4028234663852886e+38) <= 1e-6 * 3.4e38: return 3.4028234663852886e+38   # FLT_MAX: an exact f32 (`mov dword [x],0x7f7fffff`; 2026-11-24, 0x425f10)
        if 0 < x < 1.1754943508222875e-38:   # an f32 denormal: Ghidra's reading of a small INTEGER stored to a float
            return struct.unpack('<f', struct.pack('<I', round(x / 1.401298464324817e-45)))[0]   # (`mov dword [x], 1`)
        best = None
        for c in s.opts.get('fconsts', ()):   # by magnitude: `* -0.75` is parsed as -(0.75) against the constant -0.75
            c = abs(c)
            if c != 0 and abs(c - x) <= 1e-6 * c and (best is None or abs(c - x) < abs(best - x)): best = c
        if best is None: raise SyntaxError('float literal %r: no matching constant in the asm' % x)
        return best

    def global_type(s, name):
        if name in s.globals: return s.globals[name]
        return I32

    def site_type(s, name):
        """(--width-facts, site facts v6) the type of this token's access: a mixed-width global's token takes the width
        of the instruction its row cites (width_audit checked it against the asm); every other token its global's type"""
        ws = s.opts.get('width_site')
        f = ws.get(getattr(name, 'site', None)) if ws else None
        t = s.global_type(name)
        if f is None or f[0] == 'width-kept' or f[2] == t.size: return t
        return {(1, 'sx'): I8, (1, 'zx'): U8, (2, 'sx'): I16, (2, 'zx'): U16, (1, '-'): U8, (2, '-'): U16, (4, 'sx'): I32, (4, 'zx'): U32, (4, '-'): I32}[(f[2], f[3])]

    def global_addr(s, name):
        m = re.match(r'_?(?:DAT|PTR_DAT|PTR)_([0-9a-f]{8})(?:_(\d+))?$', name)
        if not m:   # Ghidra's PTR_<pointee label>_<address> (2026-11-24: PTR_s_..._004ad380, a pointer to a string)
            mp = re.match(r'_?PTR_\w*_([0-9a-f]{8})$', name)
            if mp: return int(mp.group(1), 16)
        if not m: raise SyntaxError('unknown identifier ' + name)
        if m.group(2) and name not in s.globals:   # Ghidra's piece name DAT_x_n (byte n of x): its type must be given
            raise SyntaxError('global piece %s needs --global %s=TYPE' % (name, name))
        return int(m.group(1), 16) + int(m.group(2) or 0)

    # lvalue descriptors: ('var', name, T) or ('mem', addr_expr, T) or ('sub', base_lv, off, T)
    def lvalue(s, e):
        k = e[0]
        if k == 'id':
            n = e[1]
            if n in s.mem_locals: a, t = s.mem_locals[n]; return ('mem', a, t)
            if n in s.vars: return ('var', n, s.vars[n])
            if re.match(r'_?(DAT|PTR_DAT)_', n) or re.match(r'_?PTR_\w*_[0-9a-f]{8}$', n): return ('mem', '0x%xu32' % s.global_addr(n), s.site_type(n))
            ms = re.match(r's_\w*_([0-9a-f]{8})$', n)   # a string constant's bytes (pieces of it, 2026-11-24)
            if ms: return ('mem', '0x%xu32' % int(ms.group(1), 16), U8)
            raise SyntaxError('unknown variable ' + n)
        if k == 'un' and e[1] == '*':
            p = s.ex(e[2])
            if p[1].kind != 'ptr': raise SyntaxError('deref of non-pointer %r' % (e,))
            return ('mem', p[0], p[1].to)
        if k == 'idx':
            return s.lvalue(('un', '*', ('bin', '+', e[1], e[2], 'idx')))   # tagged: element-size scaling
        if k == 'member':
            m = re.match(r'_(\d+)_(\d+)_$', e[2])
            if not m: raise SyntaxError('member ' + e[2])
            off, ln = int(m.group(1)), int(m.group(2))
            base = s.lvalue(e[1])
            t = {1: U8, 2: U16, 4: U32}.get(ln)
            if t is None: t = U32  # 3-byte subpieces handled as masked u32
            # a piece of a constant-address global: the asm at that exact address gives its sign (movsx / movzx)
            mb = re.match(r'0x([0-9a-f]+)u32$', base[1]) if base[0] == 'mem' else None
            if mb and ln in (1, 2):
                g = s.globals.get('DAT_%08x' % (int(mb.group(1), 16) + off))
                if g is not None and g.kind == 'int' and g.size == ln: t = g
            # a piece of a parameter: the sign its stack load uses (asm_param_signs, 2026-11-24)
            mp = re.match(r'param_(\d+)$', base[1]) if base[0] == 'var' else None
            if mp and ln in (1, 2) and any(pn == base[1] for pn, _ in s.params):
                # the parameter's first stack word: 1 + the earlier parameters' sizes in words (an 8-byte one takes two)
                w0 = 1
                for pn, pt in s.params:
                    if pn == base[1]: break
                    w0 += max(1, (pt.size + 3) // 4)
                sg = s.opts.get('param_signs', {}).get((w0 + off // 4, off % 4, ln))
                if sg is not None: t = {(1, True): I8, (1, False): U8, (2, True): I16, (2, False): U16}[(ln, sg)]
            return ('sub', base, off, ln, t)
        if k == 'cast':   # (T)lvalue as an lvalue: reinterpret (rare); only for same-size int types
            lv = s.lvalue(e[2])
            if lv[0] == 'mem': return ('mem', lv[1], e[1])
            return lv
        raise SyntaxError('not an lvalue: %r' % (e,))

    def read_lv(s, lv):
        if lv[0] == 'var': return (lv[1], lv[2])
        if lv[0] == 'mem':
            t = lv[2]
            if t.kind == 'ptr': return ('mem.u32(%s)' % lv[1], t)
            if t.kind == 'void': raise SyntaxError('void read')
            if t.kind == 'float' and t.size == 10: raise SyntaxError('--x87-ext: a float10 in memory (%s) is not supported' % lv[1])
            if t.kind == 'float': return ('(mem.f%d(%s) as f64)' % (8 * t.size, lv[1]), t)
            if t.rust() == 'i8': return ('(mem.u8(%s) as i8)' % lv[1], t)
            return ('mem.%s(%s)' % (t.rust(), lv[1]), t)
        if lv[0] == 'sub':
            _, base, off, ln, t = lv
            if base[0] == 'mem':
                if ln == 3:
                    return ('(mem.u32(%s.wrapping_add(%d)) & 0xffffff)' % (base[1], off), U32)
                return ('mem.%s(%s.wrapping_add(%d))' % (t.rust(), base[1], off), t)
            bv = s.read_lv(base)
            # an 8-byte base (undefined8 / longlong, e.g. a `<param>._4_2_` piece) shifts as u64, not as u32
            if bv[1].kind == 'float':   # a piece of a float variable: its bits (module 4: doubles written in 32-bit halves, fild/fistp slots)
                v = '((%s) as f64).to_bits()' % bv[0] if bv[1].size == 8 else '((%s) as f32).to_bits()' % bv[0]
            else:
                v = s.conv(bv, T('int', 8, False))[0] if (bv[1].kind == 'int' and bv[1].size == 8) else s.conv(bv, U32)[0]
            mask = (1 << (8 * ln)) - 1
            return ('(((%s >> %d) & 0x%x) as %s)' % (v, 8 * off, mask, t.rust()), t)   # parenthesised: a following .method() (module 4)

    def write_lv(s, lv, v):
        """statement string writing value v (already a (expr, T)) to lv, converted to its type"""
        if lv[0] == 'var':
            t = lv[2]
            if t.kind == 'float' and t.size == 4 and (re.match(r'(local_|[a-z]+Stack_)[0-9a-f]+$', lv[1]) or lv[1] in s.opts.get('f32vars', ())):
                # (--f32vars: register-named locals the asm spills to a 4-byte stack slot, read from the asm per function)
                # a Ghidra STACK local (local_XX: the asm keeps it in a stack slot): every store is a 4-byte fstp,
                # rounded to f32; register values (fVarN) stay f64
                return '%s = ((%s) as f32 as f64);' % (lv[1], s.conv(v, t)[0])
            if t.kind == 'float' and v[1].kind == 'int' and v[1].size == t.size and t.size in (4, 8):
                # an uncast integer of the same width assigned to a float variable: a bit reinterpretation (Ghidra prints
                # numeric conversions as casts; e.g. `<x> = CONCAT44(<x>._4_4_, <int>)` on a double)
                bits = s.conv(v, T('int', t.size, False))[0]
                return '%s = (f%d::from_bits(%s) as f64);' % (lv[1], 8 * t.size, bits)
            mf = re.fullmatch(r'\(mem\.f32\((0x[0-9a-f]+u32)\) as f64\)', v[0])
            # class fix (2026-11-24, `<int> = (&<global>)[*(byte *)(...)]`, asm: mov): the same for an
            # indexed f32 load (any address expression, one balanced load)
            if not mf and v[0].startswith('(mem.f32(') and v[0].endswith(') as f64)'):
                inner, depth, ok = v[0][len('(mem.f32('):-len(') as f64)')], 0, True
                for ch in inner:
                    depth += (ch == '(') - (ch == ')')
                    if depth < 0: ok = False; break
                if ok and depth == 0: mf = re.match(r'(.*)', inner, re.S)
            if mf and v[1].kind == 'float' and v[1].size == 4 and t.kind in ('int', 'ptr') and (t.kind == 'ptr' or t.size == 4):
                # an uncast f32 global assigned to a dword variable: a bit copy, as for stores (2026-11-18 rule); module 4
                # `<uint> = <global>` (asm: mov eax,[addr]); a numeric conversion would carry a cast
                return '%s = mem.u32(%s) as %s;' % (lv[1], mf.group(1), 'u32' if t.kind == 'ptr' else t.rust())
            return '%s = %s;' % (lv[1], s.conv(v, lv[2])[0])
        if lv[0] == 'mem':
            t = lv[2]
            if t.kind == 'float' and t.size == 10: raise SyntaxError('--x87-ext: a float10 in memory (%s) is not supported' % lv[1])
            if t.kind == 'float':   # fstp to memory: rounded to the stored width (RC = nearest)
                fv = s.conv(v, t)[0]
                if re.search(r'\(mem[,)]', fv):
                    return '{ let __a = %s; let __v = %s; mem.set_f%d(__a, __v as f%d); }' % (lv[1], fv, 8 * t.size, 8 * t.size)
                return 'mem.set_f%d(%s, (%s) as f%d);' % (8 * t.size, lv[1], fv, 8 * t.size)
            tt = U32 if t.kind == 'ptr' else U8 if t.rust() == 'i8' else t
            mf = re.fullmatch(r'\(mem\.f32\((0x[0-9a-f]+u32)\) as f64\)', v[0])
            # class fix (2026-11-24, `<int> = (&<global>)[*(byte *)(...)]`, asm: mov): the same for an
            # indexed f32 load (any address expression, one balanced load)
            if not mf and v[0].startswith('(mem.f32(') and v[0].endswith(') as f64)'):
                inner, depth, ok = v[0][len('(mem.f32('):-len(') as f64)')], 0, True
                for ch in inner:
                    depth += (ch == '(') - (ch == ')')
                    if depth < 0: ok = False; break
                if ok and depth == 0: mf = re.match(r'(.*)', inner, re.S)
            if mf and v[1].kind == 'float' and v[1].size == 4 and t.size == 4:
                # an uncast f32 global stored to a dword slot: Ghidra prints every float->int conversion as a cast,
                # so this is a plain dword copy (`mov ecx,[G]; mov [D],ecx`), bits kept (Claude, 2026-11-18)
                return 'mem.set_%s(%s, mem.%s(%s));' % (tt.rust(), lv[1], tt.rust(), mf.group(1))
            if v[1].kind == 'float' and v[1].size == 10 and tt.kind == 'int' and tt.size == 4:   # --x87-ext: fstp DWORD of a float10
                return 'mem.set_%s(%s, (%s).to_f32(%s).to_bits() as %s);' % (tt.rust(), lv[1], v[0], X87_CW, tt.rust())
            if v[1].kind == 'float' and tt.kind == 'int' and tt.size == 4:
                # any uncast float stored to a dword slot is an `fstp DWORD`: the f32 bits (generalised 2026-11-23, module 4
                # `<global>[k] = <float>` into an undefined4 array; Ghidra prints numeric conversions as casts)
                return 'mem.set_%s(%s, ((%s) as f32).to_bits() as %s);' % (tt.rust(), lv[1], s.conv(v, T('float', 8))[0], tt.rust())
            val = s.conv(v, tt)[0]
            if re.search(r'\(mem[,)]', val):   # the value calls a function that takes mem: evaluate it first (one borrow at a time)
                # (address first, as in the plain form; where the address itself reads memory the call may change,
                # the order must be checked against the asm: so far only constant addresses take this path)
                return '{ let __a = %s; let __v = %s; mem.set_%s(__a, __v); }' % (lv[1], val, tt.rust())
            return 'mem.set_%s(%s, %s);' % (tt.rust(), lv[1], val)
        if lv[0] == 'sub':
            _, base, off, ln, t = lv
            if base[0] == 'mem':
                if ln == 3:   # 3-byte piece: low 2 bytes, then the third (little endian)
                    return ('{ let __a = (%s).wrapping_add(%d); let __v = %s; mem.set_u16(__a, __v as u16); '
                            'mem.set_u8(__a.wrapping_add(2), (__v >> 16) as u8); }' % (base[1], off, s.conv(v, U32)[0]))
                return 'mem.set_%s(%s.wrapping_add(%d), %s);' % (t.rust(), base[1], off, s.conv(v, t)[0])
            bt = base[2]
            cur = s.conv(s.read_lv(base), U32)[0]
            mask = ((1 << (8 * ln)) - 1) << (8 * off)
            nv = '((%s & 0x%x) | (((%s as u32) << %d) & 0x%x))' % (cur, 0xffffffff ^ mask, s.conv(v, U32)[0], 8 * off, mask)
            return s.write_lv(base, (nv, U32))

    def ex(s, e):
        """expression -> (rust_expr, T); side effects inside blocks"""
        k = e[0]
        if k == 'fnum':   # a float literal: the exact constant of the asm (fconst), not Ghidra's printed digits
            return ('f64::from_bits(0x%016xu64)' % struct.unpack('<Q', struct.pack('<d', s.fconst(e[1])))[0], T('float', 8))
        if k == 'num':
            n = e[1]
            if n > 0xffffffff:   # a 64-bit constant (2026-11-24, 0x41e950 `& 0xffffff00ffffffff`)
                return ('0x%xu64' % n, T('int', 8, False))
            return (('0x%x' % n) + ('u32' if n > 0x7fffffff else 'i32') if n > 9 else str(n) + ('u32' if n > 0x7fffffff else 'i32'),
                    U32 if n > 0x7fffffff else I32)
        if k == 'id':
            n = e[1]
            if n in ('true', 'false'): return (n, BOOL)
            if n in s.arrays:
                a, t = s.mem_locals[n]; return (a, T('ptr', to=t))
            if n in s.vars or n in s.mem_locals or re.match(r'_?(DAT|PTR_DAT)_', n) or re.match(r'_?PTR_\w*_[0-9a-f]{8}$', n):
                return s.read_lv(s.lvalue(e))
            m = re.match(r'(?:FUN|LAB)_([0-9a-f]{8})$', n)
            if m:   # a function (or a code label: a callback inside a function) used as a value (its address, e.g. a callback table entry; 2026-11-24, 0x425b50)
                return ('0x%su32' % m.group(1).lstrip('0'), T('ptr', to=VOID))
            m = re.match(r's_\w*_([0-9a-f]{8})$', n)
            if m:   # Ghidra's name of a string literal in the exe's data: the name is the string's address (char *)
                return ('0x%su32' % m.group(1).lstrip('0'), T('ptr', to=I8))
            raise SyntaxError('unknown identifier ' + n)
        if k == 'cast':
            t = e[1]
            # class fix (2026-11-18): a memory load cast at once to a narrower integer, `(short)*(int *)p`, reads only
            # the low bytes (little-endian: same address); the full-width read touched bytes the code never uses
            # (reader-check false positives at 0x434cd0, 0x44e400, 0x436ff0)
            if t.kind == 'int' and t.size in (1, 2) and (e[2][0] in ('idx',) or (e[2][0] == 'un' and e[2][1] == '*')):
                try: lv = s.lvalue(e[2])
                except SyntaxError: lv = None
                if lv and lv[0] == 'mem' and lv[2].kind == 'int' and lv[2].size > t.size:
                    return s.read_lv(('mem', lv[1], t))
            # class fix (2026-12-06, parity finding 16, 0x40f510 / 0x40f8f0): `(uint)p[3]` of a float field at a displacement
            # no x87 float instruction of the function uses is a read of the field's bits (asm: test byte [ecx+0xc],1), not a
            # numeric conversion: converting a float needs an fld of it. As fieldbits, from the other side.
            if t.kind == 'int' and t.size == 4 and e[2][0] in ('idx', 'un') and s.floatbits(e[2]):
                return s.conv((('mem.u32(%s)' % s.lvalue(e[2])[1]), U32), t)
            # class fix (2026-11-23, 0x40fc00, found by fnsweep): `(float)((uint)F | K)` with a float F is a bit operation on
            # the stored float word (asm: mov eax,[x]; or al,K; mov [x],eax), not a float -> int -> float conversion
            x = e[2]
            if t.kind == 'float' and x[0] == 'bin' and x[1] in ('|', '&', '^') and x[2][0] == 'cast' \
                    and x[2][1].kind == 'int' and x[2][1].size == 4:
                fv = s.ex(x[2][2])
                if fv[1].kind == 'float':
                    kv = s.conv(s.ex(x[3]), U32)
                    return ('(f32::from_bits(((%s) as f32).to_bits() %s (%s)) as f64)' % (fv[0], x[1], kv[0]), T('float', 4))
            # class fix (2026-11-24, see asm_fi_disps): `(float)p[k]` of a 4-byte integer load at a displacement no fi*
            # instruction of the function uses is a bit copy of a float field
            # (plain globals excluded, 2026-11-24: a float conversion of the global 0x7bd964 in 0x40d1a0 is a real fild of a stack copy the
            # compiler makes with mov, so the global's own address never appears in an fi* operand)
            if t.kind == 'float' and t.size == 4 and x[0] != 'id' and s.fieldbits(x):
                lv = s.lvalue(x)
                return ('(f32::from_bits(mem.u32(%s)) as f64)' % lv[1], T('float', 4))
            # class fix (2026-11-23, a hang): `(double)CONCAT44(<x>._4_4_, n)` stores n into the low dword of
            # a double slot (asm: mov [esp+x],reg), a bit reinterpretation; a numeric conversion made the loop count garbage
            if t.kind == 'float' and t.size == 8 and x[0] == 'call' and x[1][0] == 'id' and x[1][1] == 'CONCAT44':
                return ('f64::from_bits(%s)' % s.ex(x)[0], T('float', 8))
            v = s.ex(e[2])
            if t.kind == 'ptr': return (s.conv(v, U32)[0], t)
            if t.kind == 'void': return v
            if t.kind == 'float' and v[1].kind == 'float' and t.size == 10: return s.conv(v, t)   # --x87-ext: (float10) of a value
            if t.kind == 'float' and v[1].kind == 'float' and v[1].size == 10: return s.x87_cast(e, t, v)   # --x87-ext: site check
            # --narrow-casts (opt-in, default off; another port, 2026-12-06, DM + advisor): an EXPLICIT narrowing cast in the
            # text, (float) of a double / float10 value, is a real f32 rounding where the original goes through a 4-byte
            # slot (fst/fstp m32 then reload; the x87 oracle showed it). Implicit conversions keep the x87-register rule.
            # Sites are numbered in parse order per function (0, 1, ...); 'all' or a comma list of the allowed ordinals,
            # which a port takes from the site check (a store to a 4-byte operand at the cast's defining op).
            if t.kind == 'float' and t.size == 4 and v[1].kind == 'float' and v[1].size > 4 and 'narrow' in s.opts:
                ids = s.__dict__.setdefault('narrow_ids', {})
                k_site = ids.setdefault(id(e), len(ids))   # stable when an expression is translated more than once
                fire = s.opts['narrow'] == 'all' or k_site in s.opts['narrow']
                if k_site == len(ids) - 1 and k_site not in s.opts.setdefault('narrow_seen', set()):
                    s.opts['narrow_seen'].add(k_site)
                    s.opts.setdefault('narrow_rows', []).append((k_site,) + getattr(t, 'pos', (0, 0)) + (int(fire),))
                if fire:
                    return ('((%s) as f32 as f64)' % v[0], t)
            return s.conv(v, t)
        if k == 'un':
            op = e[1]
            if op == '*': return s.read_lv(s.lvalue(e))
            if op == '&':
                x = e[2]
                mc = re.match(r'(?:FUN|LAB)_([0-9a-f]{8})$', x[1]) if x[0] == 'id' else None
                if mc: return ('0x%su32' % mc.group(1).lstrip('0'), T('ptr', to=VOID))   # &code: its address (2026-11-24)
                if x[0] == 'id' and (re.match(r'_?(DAT|PTR_DAT)_', x[1]) or re.match(r'_?PTR_\w*_[0-9a-f]{8}$', x[1])):
                    return ('0x%xu32' % s.global_addr(x[1]), T('ptr', to=s.global_type(x[1])))
                if x[0] == 'id' and x[1] in s.mem_locals:
                    a, t = s.mem_locals[x[1]]; return (a, T('ptr', to=t))
                lv = s.lvalue(x)
                if lv[0] == 'mem': return (lv[1], T('ptr', to=lv[2]))
                raise SyntaxError('& of %r' % (x,))
            v = s.ex(e[2])
            if op == '!': return ('(!%s)' % s.truth(v)[0], BOOL)
            v = s.promote(v)
            if v[1].kind == 'float' and v[1].size == 10 and op == '-': return ('(%s).fchs(%s)' % (v[0], X87_CW), v[1])   # --x87-ext
            if v[1].kind == 'float' and op == '-': return ('(-%s)' % v[0], v[1])
            if op == '-': return ('%s.wrapping_neg()' % v[0], v[1])
            if op == '~': return ('(!%s)' % v[0], v[1])   # parenthesised: a following .method() must not bind first (2026-11-23, 0x407970 ~x + 1)
        if k == 'bin':
            op, a, b = e[1], e[2], e[3]
            if op in ('&&', '||'):
                return ('(%s %s %s)' % (s.truth(s.ex(a))[0], op, s.truth(s.ex(b))[0]), BOOL)
            va, vb = s.ex(a), s.ex(b)
            if (va[1].kind == 'float' and va[1].size == 10) or (vb[1].kind == 'float' and vb[1].size == 10): return s.x87_bin(op, va, vb)   # --x87-ext
            if va[1].kind == 'float' or vb[1].kind == 'float':   # x87 arithmetic: f64 (53-bit precision)
                F = T('float', 8); fa, fb = s.conv(va, F)[0], s.conv(vb, F)[0]
                if op in ('==', '!=', '<', '>', '<=', '>='):
                    # x87 compare (review 2026-11-30 D2): its result on an unordered (NaN) operand is the original's, from the
                    # decompile made with the NaN terms kept (--nan); a compare with no known class stops the translation
                    cls = s.opts.get('nancls', {}).get(getattr(op, 'idx', None))
                    if cls not in ('T', 'F'):
                        raise SyntaxError('float compare %r (operator %s) has no x87 NaN class: give --nan, or a --nanclass override' % (op, getattr(op, 'idx', None)))
                    return ('crate::gen::c_fcmp(%s, %s, %d, %s)' % (fa, fb, REL_OPS.index(op), 'true' if cls == 'T' else 'false'), BOOL)
                if op in ('+', '-', '*', '/'): return ('(%s %s %s)' % (fa, op, fb), F)
                raise SyntaxError('float operator ' + op)
            # `&DAT_x + n`: Ghidra writes this form for UNTYPED (byte) symbols and scales n itself (`+ i * 4`,
            # `+ id * 0x10`); the element type of x seen in the asm applies only to the index form (&DAT_x)[i]
            # class fix (2026-11-24, `&<global> + i * 5` with the global an undefined4 = 20 bytes): when the
            # decompiler declares the symbol with a sized type (--ghidra-types), n counts elements of that size
            written = len(e) == 4   # not the lowered form of an index expression (&DAT_x)[i]
            gsz = s.opts.get('gsize', {})
            def addr_elem(x):
                n = x[2][1].lstrip('_'); k = gsz.get(n, 1)
                return T('ptr', to={1: U8, 2: U16, 4: U32, 8: T('int', 8, False)}[k])
            if written and op in ('+', '-') and a[0] == 'un' and a[1] == '&' and a[2][0] == 'id' and re.match(r'_?DAT_', a[2][1]):
                va = (va[0], addr_elem(a))
            if written and op == '+' and b[0] == 'un' and b[1] == '&' and b[2][0] == 'id' and re.match(r'_?DAT_', b[2][1]):
                vb = (vb[0], addr_elem(b))
            # pointer arithmetic
            if op in ('+', '-') and va[1].kind == 'ptr' and vb[1].kind != 'ptr':
                n = s.conv(s.promote(vb), U32)[0]; sz = va[1].elem_size()
                f = 'wrapping_add' if op == '+' else 'wrapping_sub'
                return ('%s.%s(%s.wrapping_mul(%d))' % (va[0], f, n, sz), va[1])
            if op == '+' and vb[1].kind == 'ptr':
                return s.ex(('bin', '+', b, a))
            if op == '-' and va[1].kind == 'ptr' and vb[1].kind == 'ptr':
                return ('((%s.wrapping_sub(%s) as i32) / %d)' % (va[0], vb[0], va[1].elem_size()), I32)
            if op in ('==', '!=', '<', '>', '<=', '>='):
                if va[1].kind == 'ptr' or vb[1].kind == 'ptr':
                    return ('(%s %s %s)' % (s.conv(va, U32)[0], op, s.conv(vb, U32)[0]), BOOL)
                # class fix (2026-11-24, `<param>[k] == -1` with the parameter an undefined2 *): Ghidra writes the
                # x86 `cmp word/byte, -1` as a narrow unsigned operand against a negative literal; promoted, it could never
                # be equal. ==/!= of an unsigned 8/16-bit operand and a negative literal compares at that width.
                if op in ('==', '!='):
                    for x, lit, vx in ((va, b, vb), (vb, a, va)):
                        if x[1].kind == 'int' and not x[1].signed and x[1].size in (1, 2) and lit[0] == 'un' and lit[1] == '-' and lit[2][0] == 'num':
                            nt = I16 if x[1].size == 2 else I8
                            return ('((%s as %s) as i32 %s %s)' % (x[0], nt.rust(), op, s.promote(vx)[0]), BOOL)
                pa, pb, t = s.arith_pair(va, vb)
                return ('(%s %s %s)' % (pa[0], op, pb[0]), BOOL)
            if op in ('<<', '>>'):
                pa = s.promote(va); pb = s.conv(s.promote(vb), U32)
                f = 'wrapping_shl' if op == '<<' else 'wrapping_shr'
                return ('%s.%s(%s)' % (pa[0], f, pb[0]), pa[1])
            pa, pb, t = s.arith_pair(va, vb)
            if op == '+': return ('%s.wrapping_add(%s)' % (pa[0], pb[0]), t)
            if op == '-': return ('%s.wrapping_sub(%s)' % (pa[0], pb[0]), t)
            if op == '*': return ('%s.wrapping_mul(%s)' % (pa[0], pb[0]), t)
            if op == '/': return ('c_div_%s(%s, %s)' % (t.rust(), pa[0], pb[0]), t)
            if op == '%': return ('c_rem_%s(%s, %s)' % (t.rust(), pa[0], pb[0]), t)
            if op in ('&', '|', '^'): return ('(%s %s %s)' % (pa[0], op, pb[0]), t)
            raise SyntaxError('op ' + op)
        if k == '?:':
            c = s.truth(s.ex(e[1]))[0]; a = s.ex(e[2]); b = s.ex(e[3])
            if any(x[1].kind == 'float' and x[1].size == 10 for x in (a, b)): raise SyntaxError('--x87-ext: float10 operands of ?: are not supported')
            pa, pb, t = s.arith_pair(a, b)
            return ('(if %s { %s } else { %s })' % (c, pa[0], pb[0]), t)
        if k == 'asg':
            st = s.asg_stmt(e)
            lv = s.lvalue(e[2])
            return ('{ %s %s }' % (st, s.read_lv(lv)[0]), s.read_lv(lv)[1])
        if k == 'comma':
            st = s.stmt_of_expr(e[1])
            v = s.ex(e[2])
            return ('{ %s %s }' % (st, v[0]), v[1])
        if k in ('idx', 'member'):
            return s.read_lv(s.lvalue(e))
        if k == 'call': return s.call(e)
        if k in ('preinc', 'postinc'):
            lv = s.lvalue(e[2]); cur = s.read_lv(lv)
            one = ('1i32', I32)
            if cur[1].kind == 'ptr': nv = ('%s.wrapping_%s(%d)' % (cur[0], 'add' if e[1] == '++' else 'sub', cur[1].elem_size()), cur[1])
            else:
                pa, pb, t = s.arith_pair(cur, one)
                nv = ('%s.wrapping_%s(%s)' % (pa[0], 'add' if e[1] == '++' else 'sub', pb[0]), t)
            s.tmp += 1; tv = '_t%d' % s.tmp
            if k == 'preinc': return ('{ %s %s }' % (s.write_lv(lv, nv), s.read_lv(lv)[0]), cur[1])
            return ('{ let %s = %s; %s %s }' % (tv, cur[0], s.write_lv(lv, nv), tv), cur[1])
        raise SyntaxError('expr %r' % (e,))

    def call(s, e):
        f = e[1]
        if f[0] == 'cast': f = f[2]
        # a call through a cast function pointer in the exe's data (2026-11-24, the loader's mode-dependent callback at
        # 0x4ac118): the cast inside the
        # dereference is dropped, and PTR_<label>_<addr> names count like PTR_<addr>
        if f[0] == 'un' and f[1] == '*' and f[2][0] == 'cast': f = ('un', '*', f[2][2])
        if f[0] == 'un' and f[1] == '*' and f[2][0] == 'id' and re.match(r'_?(?:DAT|PTR(?:_\w+?)?)_[0-9a-f]{8}$', f[2][1]):   # PTR_: typed GL slots (module 4)
            # `(*DAT_x)(args)`: a call through a function pointer in the exe's data (the renderer's back-end table
            # 0x4b1a74..0x4b1aa4): the host's `indirect` hook, by contract writing nothing the simulation reads
            # arguments as the stack words the caller pushes (class fix 2026-11-23, module 4 GL slots): a float argument
            # is rounded to f32 (`(x as f32).to_bits()`; before, the f64 bits were truncated), a double takes two words
            words = []
            # a GL slot with a known prototype (--glslots / --glprotos, module 4): each argument converted to the declared
            # parameter type, as the C compiler did (literals like 1.0 are doubles in C; glClearColor takes floats)
            proto = s.opts.get('glproto', {}).get(int(f[2][1][-8:], 16))
            for ai, x in enumerate(e[2]):
                v = s.ex(x)
                pt = proto[ai] if proto and ai < len(proto) else None
                if pt == 'float':
                    # an integer memory load handed to a float GL parameter that no fi* instruction converts is the word's
                    # own bits (`push dword [0x6235e0]`: the fade's float words, 2026-11-24 logo screens drew at z = -1e9)
                    if v[1].kind == 'int' and v[1].size == 4 and s.fieldbits(x):
                        words.append('(%s) as u32' % v[0]); continue
                    words.append('((%s) as f32).to_bits()' % (s.conv(v, T('float', 8))[0] if v[1].kind == 'float' else '(%s) as f64' % s.conv(v, I32)[0]))
                    continue
                if pt == 'double':
                    dv = s.conv(v, T('float', 8))[0] if v[1].kind == 'float' else '(%s) as f64' % s.conv(v, I32)[0]
                    words += ['((%s) as f64).to_bits() as u32' % dv, '(((%s) as f64).to_bits() >> 32) as u32' % dv]
                    continue
                if pt in ('uint', 'int', 'ptr', 'byte') and v[1].kind == 'float':
                    raise SyntaxError('float argument %d to an integer GL parameter (slot %s)' % (ai, f[2][1]))
                if v[1].kind == 'float' and v[1].size == 8:
                    words += ['((%s) as f64).to_bits() as u32' % v[0], '(((%s) as f64).to_bits() >> 32) as u32' % v[0]]
                elif v[1].kind == 'float':
                    words.append('((%s) as f32).to_bits()' % v[0])
                else:
                    words.append(s.conv(s.as_int(v), U32)[0])
            args = ', '.join(words)
            return ('crate::kinds::indirect(mem, sim, out, 0x%su32, &[%s])' % (f[2][1][-8:].lstrip('0'), args), U32)
        # a COM method call `(**(code **)(*OBJ + OFF))(OBJ, args)` (2026-11-24, module 5 DirectSound): the host's
        # com_call(object pointer, vtable offset, the stack words incl. `this`); the host implements the methods by offset
        if f[0] == 'un' and f[1] == '*' and f[2][0] == 'un' and f[2][1] == '*':
            g = f[2][2]
            while g[0] == 'cast': g = g[2]
            if g[0] == 'bin' and g[1] == '+' and g[3][0] == 'num' and g[2][0] == 'un' and g[2][1] == '*':
                objv = s.conv(s.as_int(s.ex(g[2][2])), U32)[0]
                words = []
                for x in e[2]:
                    v = s.ex(x)
                    if v[1].kind == 'float' and v[1].size == 8:
                        words += ['((%s) as f64).to_bits() as u32' % v[0], '(((%s) as f64).to_bits() >> 32) as u32' % v[0]]
                    elif v[1].kind == 'float':
                        words.append('((%s) as f32).to_bits()' % v[0])
                    else:
                        words.append(s.conv(s.as_int(v), U32)[0])
                return ('out.com_call(mem, %s, 0x%xu32, &[%s])' % (objv, g[3][1], ', '.join(words)), U32)
        if f[0] != 'id': raise SyntaxError('indirect call %r' % (f,))
        name = f[1]
        m = re.match(r'CONCAT(\d)(\d)$', name)
        if m:   # CONCATnm(hi, lo): hi's low n bytes above lo's low m bytes
            n, mm = int(m.group(1)), int(m.group(2))
            hi = s.conv(s.as_int(s.ex(e[2][0])), U32)[0]; lo = s.conv(s.as_int(s.ex(e[2][1])), U32)[0]
            tot = n + mm; t = {1: U8, 2: U16, 4: U32}.get(tot, U32)
            if tot == 8:   # CONCAT44 and the like: a 64-bit value (module 4: doubles assembled from 32-bit halves)
                v = '((((%s as u64) & 0x%x) << %d) | ((%s as u64) & 0x%x))' % (hi, (1 << (8 * n)) - 1, 8 * mm, lo, (1 << (8 * mm)) - 1)
                return (v, T('int', 8, False))
            v = '(((%s & 0x%x) << %d) | (%s & 0x%x))' % (hi, (1 << (8 * n)) - 1, 8 * mm, lo, (1 << (8 * mm)) - 1)
            return ('(%s as %s)' % (v, t.rust()), t)
        if name == 'CARRY4':   # CARRY4(a, b): carry out of the unsigned 32-bit addition a + b
            a_ = s.conv(s.as_int(s.ex(e[2][0])), U32)[0]; b_ = s.conv(s.as_int(s.ex(e[2][1])), U32)[0]
            return ('(%s).overflowing_add(%s).1' % (a_, b_), BOOL)
        m = re.match(r'SUB(\d)(\d)$', name)
        if m:   # SUBnm(x, k): m bytes of the n-byte x starting at byte k
            mm = int(m.group(2)); k2 = e[2][1]
            if k2[0] != 'num': raise SyntaxError('SUB offset')
            x = s.conv(s.as_int(s.ex(e[2][0])), U32)[0]; t = {1: U8, 2: U16, 4: U32}[mm]
            return ('((%s >> %d) as %s)' % (x, 8 * k2[1], t.rust()), t)
        if name not in s.calls: raise SyntaxError('no call table entry for ' + name)
        ent = s.calls[name]
        if s.opts.get('x87ext') and len(ent) > 3: ent = ent[3]   # --x87-ext: the row's x87 form (float10 arguments / result)
        tmpl, ptypes, rtype = ent[:3]
        args = []
        # class fix (2026-11-24, module 4 0x424ef0(double, double) called as (x, 0x9ca890, 0x9ca894) and
        # (0, 0, 0x9999999a, 0x3ff19999)): when a call has more arguments than the callee's parameters, a double parameter
        # whose argument is not already a float takes two stack words (low, high) and gets their bits
        ea = list(e[2])
        if len(ea) > len(ptypes) and 'double' in ptypes:
            regroup, j = [], 0
            for i, pt in enumerate(ptypes):
                if j >= len(ea): break
                if pt == 'double' and len(ea) - j > len(ptypes) - i and s.ex(ea[j])[1].kind != 'float':
                    regroup.append(('cast', T('float', 8), ('call', ('id', 'CONCAT44'), [ea[j + 1], ea[j]]))); j += 2
                else:
                    regroup.append(ea[j]); j += 1
            e = (e[0], e[1], regroup + ea[j:])
        # variadic entries (2026-11-24, the loader's sprintf / fprintf): ptypes ending in '...' take the fixed ones as
        # usual; the rest become the stack words of a C vararg call (`{va}` = &[u32]): floats are promoted to double
        # and pushed as two words (low, high), everything else as one word
        if ptypes and ptypes[-1] == '...':
            fixed = ptypes[:-1]; words = []
            for a in e[2][len(fixed):]:
                v = s.ex(a)
                if v[1].kind == 'float':
                    b = '(%s).to_bits()' % s.conv(v, T('float', 8))[0]
                    words += ['(%s as u32)' % b, '((%s >> 32) as u32)' % b]
                else:
                    words.append(s.conv(v, U32)[0])
            va = '&[%s]' % ', '.join(words)
            e = (e[0], e[1], e[2][:len(fixed)]); ptypes = fixed
            tmpl = tmpl.replace('{va}', va.replace('{', '{{').replace('}', '}}'))
        for i, a in enumerate(e[2]):
            v = s.ex(a)
            pt = parse_ctype(ptypes[i]) if i < len(ptypes) else v[1]
            if pt.kind == 'float' and pt.size == 4 and not tmpl.startswith('crate::helpers::x87'):
                args.append('((%s) as f32 as f64)' % s.conv(v, pt)[0])   # a float argument is pushed as 4 bytes (f32)
            else:
                args.append(s.conv(v, pt)[0])
        try: code = tmpl.format(*args)
        except IndexError: raise SyntaxError('call %s: %d argument(s) for the template %r (Ghidra dropped arguments?)' % (name, len(args), tmpl))
        return (code, parse_ctype(rtype) if rtype else VOID)

    def floatbits(s, x):
        """x is a 4-byte float memory load at a constant displacement that no x87 float instruction uses (finding 16)"""
        fl = s.opts.get('fl_disps')
        if fl is None: return False
        try: lv = s.lvalue(x)
        except SyntaxError: return False
        if lv[0] != 'mem' or lv[2].kind != 'float' or lv[2].size != 4: return False
        d = None
        if x[0] == 'idx' and x[2][0] == 'num': d = 4 * x[2][1]
        elif x[0] == 'un' and x[1] == '*':
            y = x[2]
            while y[0] == 'cast': y = y[2]
            if y[0] == 'bin' and y[1] == '+' and y[3][0] == 'num': d = y[3][1]
        return d is not None and d not in fl

    def fieldbits(s, x, store=False):
        """x is a 4-byte integer memory load at a constant displacement that no fi* instruction uses (asm_fi_disps)"""
        fi = s.opts.get('fi_disps')
        if fi is None or x[0] not in ('idx', 'un', 'id'): return False
        if x[0] == 'un' and x[1] != '*': return False
        if x[0] == 'id' and not re.match(r'_?DAT_', x[1]): return False
        try: lv = s.lvalue(x)
        except SyntaxError: return False
        if lv[0] != 'mem' or lv[2].kind not in ('int', 'ptr') or (lv[2].kind == 'int' and lv[2].size != 4): return False
        # MSVC converts an unsigned 32-bit value with a 64-bit stack temporary (mov [esp+x],v; mov [esp+x+4],0;
        # fild QWORD [esp+x]), so no fi* uses the field's displacement: an unsigned load in a function with fild QWORD is
        # a conversion (2026-11-24, module 5 0x401000 `(float)*(uint *)(fmt + 8)`)
        if not store and lv[2].kind == 'int' and not lv[2].signed and s.opts.get('fild_qword'): return False
        d = None
        if x[0] == 'id': d = s.global_addr(x[1])
        elif x[0] == 'idx' and x[2][0] == 'num': d = 4 * x[2][1]
        elif x[0] == 'un':
            y = x[2]
            while y[0] == 'cast': y = y[2]
            if y[0] == 'bin' and y[1] == '+' and y[3][0] == 'num': d = y[3][1]
            elif y[0] == 'id' and y[1] in s.vars: d = 0
        # a store also needs an fstp / fst DWORD at that displacement (2026-11-24: `(int)ROUND(x)` is fistp to a stack
        # temp + mov, 0x40f150)
        return d is not None and d not in fi and (not store or d in s.opts.get('fst_disps', ()))

    def asg_stmt(s, e):
        op, l, r = e[1], e[2], e[3]
        # class fix (2026-11-24, see asm_fi_disps): `p[k] = (int)(float expr)` at a displacement no fi* instruction
        # (fistp) uses is an fstp of a float field of an int-typed object: a bit store of the f32
        if op == '=' and r[0] == 'cast' and r[1].kind == 'int' and r[1].size == 4 and not (r[2][0] == 'call' and r[2][1] == ('id', 'ROUND')) and s.fieldbits(l, store=True):
            v = s.ex(r[2])
            if v[1].kind == 'float':
                return 'mem.set_u32(%s, ((%s) as f32).to_bits());' % (s.lvalue(l)[1], v[0])
        lv = s.lvalue(l)
        if op == '=':
            return s.write_lv(lv, s.ex(r))
        b = op[:-1]
        cur_e = l
        return s.write_lv(lv, s.ex(('bin', b, cur_e, r)))

    def stmt_of_expr(s, e):
        if e[0] == 'asg': return s.asg_stmt(e)
        if e[0] == 'comma': return s.stmt_of_expr(e[1]) + ' ' + s.stmt_of_expr(e[2])
        if e[0] in ('preinc', 'postinc'): return 'let _ = %s;' % s.ex(e)[0]
        v = s.ex(e)
        return ('let _ = %s;' % v[0]) if v[1].kind != 'void' else '%s;' % v[0]

    def stmts(s, body, ind, loopctx=None):
        out = []
        for st in body: out += s.stmt(st, ind, loopctx)
        return out

    def stmt(s, st, ind, loopctx):
        p = '    ' * ind; k = st[0]
        if (s.opts.get('trace') or (isinstance(st[-1], int) and st[-1] in s.opts.get('stale_lines', ()))) and k in ('if', 'expr', 'return'):
            return [p + 'crate::gen::tr(0x%s, %d);' % (s.opts['fid'], st[-1])] + s.stmt_untraced(st, ind, loopctx)
        return s.stmt_untraced(st, ind, loopctx)

    def stmt_untraced(s, st, ind, loopctx):
        p = '    ' * ind; k = st[0]
        if k == 'block': return s.stmts(st[1], ind, loopctx)
        if k == 'lblock':   # labeled block (from forward gotos): `break 'label` leaves it
            return [p + '%s: {' % st[1]] + s.stmts(st[2], ind + 1, loopctx) + [p + '}']
        if k == 'expr': return [p + s.stmt_of_expr(st[1])]
        if k == 'if':
            out = [p + 'if %s {' % s.truth(s.ex(st[1]))[0]] + s.stmts(st[2], ind + 1, loopctx)
            if st[3] is not None:
                out += [p + '} else {'] + s.stmts(st[3], ind + 1, loopctx)
            return out + [p + '}']
        if k == 'while':
            # always labeled: an unlabeled break/continue may not cross a labeled block (tail_dup / forward gotos)
            if st[3]: ll = st[3]
            else: s.tmp += 1; ll = "'w%d" % s.tmp
            return [p + ll + ': while %s {' % s.truth(s.ex(st[1]))[0]] + s.stmts(st[2], ind + 1, ('while', ll)) + [p + '}']
        if k == 'do':
            # do { body } while (c); -> loop { 'body: { body } if !c { break } }  (continue = break 'body)
            s.tmp += 1; bl = "'b%d" % s.tmp
            ll = st[3] or "'l%d" % s.tmp
            tail = [] if st[2] == ('id', 'true') else [p + '    if !%s { break; }' % s.truth(s.ex(st[2]))[0]]
            return ([p + ll + ': loop {', p + '    %s: {' % bl] + s.stmts(st[1], ind + 2, ('do', bl, ll)) +
                    [p + '    }'] + tail + [p + '}'])
        if k == 'for':
            s.tmp += 1; bl = "'b%d" % s.tmp
            ll = st[5] or "'l%d" % s.tmp
            out = []
            if st[1] is not None: out.append(p + s.stmt_of_expr(st[1]))
            out.append(p + ll + ': loop {')
            if st[2] is not None: out.append(p + '    if !%s { break; }' % s.truth(s.ex(st[2]))[0])
            out += [p + '    %s: {' % bl] + s.stmts(st[4], ind + 2, ('do', bl, ll)) + [p + '    }']
            if st[3] is not None: out.append(p + '    ' + s.stmt_of_expr(st[3]))
            return out + [p + '}']
        if k == 'switch':
            # C semantics with fallthrough: arms run in source order once one matched (or, for the default arm, when
            # no case matches); `break` leaves the labeled block; `continue` belongs to the enclosing loop
            s.tmp += 1; lab = "'sw%d" % s.tmp; sv = '__s%d' % s.tmp; mv = '__m%d' % s.tmp
            v, t = s.ex(st[1])
            if t.kind == 'bool': v, t = s.conv((v, t), I32)
            cases = [s.conv(s.ex(l), t)[0] for labels, _ in st[2] for l in labels if l != 'default']
            anyc = ' || '.join('%s == %s' % (sv, c) for c in cases) or 'false'
            out = [p + '%s: {' % lab, p + '    let %s = %s;' % (sv, v), p + '    let mut %s = false;' % mv]
            for labels, body in st[2]:
                conds = ['%s == %s' % (sv, s.conv(s.ex(l), t)[0]) for l in labels if l != 'default']
                if 'default' in labels: conds.append('!(%s)' % anyc)
                out.append(p + '    if %s || %s {' % (mv, ' || '.join(conds)))
                out.append(p + '        %s = true;' % mv)
                out += s.stmts(body, ind + 2, ('switch', lab, loopctx))
                out.append(p + '    }')
            return out + [p + '}']
        if k == 'return':
            if st[1] is None: return [p + 'return;']
            return [p + 'return %s;' % s.conv(s.ex(st[1]), s.rt)[0]]
        if k == 'break':
            if st[1]: return [p + 'break %s;' % st[1]]
            if loopctx and loopctx[0] == 'switch': return [p + 'break %s;' % loopctx[1]]   # out of the switch
            if loopctx and loopctx[0] == 'do': return [p + 'break %s;' % loopctx[2]]   # out of the do/for loop
            if loopctx and loopctx[0] == 'while': return [p + 'break %s;' % loopctx[1]]
            return [p + 'break;']
        if k == 'continue':
            while loopctx and loopctx[0] == 'switch': loopctx = loopctx[2]   # continue belongs to the enclosing loop
            if loopctx and loopctx[0] == 'do': return [p + 'break %s;' % loopctx[1]]
            if loopctx and loopctx[0] == 'while': return [p + 'continue %s;' % loopctx[1]]
            return [p + 'continue;']
        raise SyntaxError('stmt %r' % (st,))

    def find_addr_taken(s, body):
        found = set()
        def walk(x):
            if isinstance(x, tuple):
                if x and x[0] == 'un' and x[1] == '&' and isinstance(x[2], tuple) and x[2][0] == 'id':
                    found.add(x[2][1])
                for y in x: walk(y)
            elif isinstance(x, list):
                for y in x: walk(y)
        walk(body)
        return found

    def generate(s, name, body):
        taken = s.find_addr_taken(body)
        lt = s.opts.get('localtypes', {})
        s.decls = [(n, parse_ctype(lt[n]) if n in lt else t, arr) for n, t, arr in s.decls]
        lines = []
        # Stack locals live in a frame of their own on the scratch stack (crate::gen::Frame): Ghidra's local_XX
        # are at stack offset -XX, so neighbours keep their layout (a decompile can pass the address of one local as a
        # vector of three); other address-taken locals and arrays go below them.
        def sz(t, arr): return (t.size if t.kind == 'int' else 4) * (int(arr) if arr else 1)
        stackmax = 0
        # class fix (2026-11-24: a callee fills a stack object through its address and Ghidra splits the object into an
        # array, a <x>Stack_NN and a further local): Ghidra's <x>Stack_NN names are stack offsets too, so they share the frame layout
        SR = r'(?:local_|[a-z]+Stack_)([0-9a-f]+)$'
        for n, t, arr in s.decls:
            m = re.match(SR, n)
            if m: stackmax = max(stackmax, int(m.group(1), 16))
        top = (stackmax + 3) & ~3
        off = top
        framed = False
        for n, t, arr in s.decls:
            if arr: s.arrays.add(n)
            m = re.match(SR, n)
            if m and (n in taken or arr or any(x in taken or a for x, _, a in s.decls if re.match(SR, x))):
                s.mem_locals[n] = ('__f.0.wrapping_add(0x%x)' % (top - int(m.group(1), 16)), t); framed = True
            elif n in taken or arr:
                s.mem_locals[n] = ('__f.0.wrapping_add(0x%x)' % off, t); off += (sz(t, arr) + 3) & ~3; framed = True
            else:
                s.vars[n] = t
                lines.append('    let mut %s: %s = %s;' % (n, t.rust(), 'false' if t.kind == 'bool' else (X87_T + '::zero()' if t.size == 10 else '0.0') if t.kind == 'float' else '0'))
        # class fix (2026-11-23, module 4: 0x414590 / 0x414b40 take &param_N): when a parameter's address is taken, all
        # parameters get a block in the frame laid out as on the caller's stack (4 bytes each, 8 for double), filled on
        # entry; the code then reads and writes them there (the address of a parameter is often used as a vector of parameters)
        if any(pn in taken for pn, _ in s.params):
            pinit = []
            for pn, pt in s.params:
                w = 8 if (pt.kind == 'float' and pt.size == 8) else 4
                s.mem_locals[pn] = ('__f.0.wrapping_add(0x%x)' % off, pt)
                a = '__f.0.wrapping_add(0x%x)' % off
                if pt.kind == 'float' and pt.size == 8: pinit.append('    mem.set_f64(%s, %s);' % (a, pn))
                elif pt.kind == 'float': pinit.append('    mem.set_f32(%s, %s as f32);' % (a, pn))
                elif pt.kind == 'ptr': pinit.append('    mem.set_u32(%s, %s);' % (a, pn))
                else: pinit.append('    mem.set_u32(%s, (%s as i64 as u32));' % (a, pn))
                off += w
            framed = True
            lines += pinit
        if framed:
            # the frame is zeroed on entry: a local the C code reads before writing (the original's stack garbage,
            # e.g. a local that two small vector functions store before writing it) is 0 in the port, independent of earlier calls
            fs = (off + 15) & ~15
            lines.insert(0, '    let __f = crate::gen::Frame::new(0x%x); crate::gen::frame_enter(mem, __f.0, 0x%x);' % (fs, fs))
        # diagnostics: the generated-function call stack (crate::gen::where_now)
        if re.match(r'f_[0-9a-f]{8}$', name):
            # entry guard (call stack for diagnostics) and the harness's entry hook (memory dump when armed; no-op else)
            # the entry hook also gets the call's arguments as words (leftover-read table: per-call slot of an argument)
            argw = ', '.join('(%s as u32)' % pn if pt.kind != 'float' else '(%s as f32).to_bits()' % pn for pn, pt in s.params)
            lines.insert(0, '    let __g = crate::gen::Enter::new(0x%x); crate::mem::dump_at(mem, 0x%x, &[%s]);' % (int(name.split('_')[-1], 16), int(name.split('_')[-1], 16), argw))
        else:
            lines.insert(0, '    let __g = crate::gen::Enter::new(0);')
        lines += s.stmts(body, 1)
        sig = ', '.join('mut %s: %s' % (pn, (pt.rust() if pt.kind != 'ptr' else 'u32')) for pn, pt in s.params)
        ret = '' if s.rt.kind == 'void' else ' -> ' + s.rt.rust()
        hdr = ['/// Generated by %s from %s (Ghidra decompile, NA 1.6). Do not edit: fix the tool.' % (VERSION, s.opts['src']),
               '#[allow(unused_mut, unused_variables, unused_parens, unused_assignments, non_snake_case, unused_labels, unreachable_code)]',
               'pub fn %s(mem: &mut Mem, sim: &Sim, out: &mut dyn OutsideB%s)%s {' % (name, (', ' + sig) if sig else '', ret)]
        if s.rt.kind != 'void':
            lines.append('    #[allow(unreachable_code)] Default::default() // C falls off the end: undefined; not reached in the decompile')
        return '\n'.join(hdr + lines + ['}'])

def stale_stores(src):
    """Class fix (2026-11-18): stores of stack locals that the original copies with (partly) uninitialised bytes.
    A 4-byte local that is never assigned, or only as `L = CONCAT22(L._2_2_, x)` (keeps its own high half), or
    `L = CONCAT22(x, L._0_2_)` (keeps its low half), and is stored whole (`<lvalue> = L;`) carries stack garbage in
    those bytes (0x4081c0, 0x408260, 0x408b00). Returns [(line, lo, hi)] for those store lines (1-based)."""
    lines = src.split('\n'); out = []
    for m in re.finditer(r'^\s+(?:undefined4|int|uint|dword)\s+(local_[0-9a-f]+);$', src, re.M):
        L = m.group(1)
        asg = [l for l in lines if re.match(r'\s*%s\s*=(?!=)' % L, l)]
        joined = '\n'.join(lines)
        if not asg: lo, hi = 0, 4
        elif all(re.search(r'%s\s*=\s*CONCAT22\(%s\._2_2_' % (L, L), l) for l in asg) or ('%s._2_2_' % L in joined and len(asg) == joined.count('%s = CONCAT22(%s._2_2_' % (L, L))): lo, hi = 2, 4
        elif all(re.search(r'%s\._0_2_\)' % L, l) for l in asg): lo, hi = 0, 2
        else: continue
        for i, l in enumerate(lines):
            if re.match(r'\s*[^=;]*[\]\)][^=;]*=\s*%s;\s*$' % L, l) or re.match(r'\s*\*[^=;]*=\s*%s;\s*$' % L, l):
                out.append((i + 1, lo, hi))
    return out

def merge_split_locals(src, notes):
    """Class fix (2026-11-18, 0x44c170): Ghidra splits one stack object into a local array and the scalar locals after
    it (an `int` array of 3 followed by an undefined4 = one 6-dword object a callee fills through the array). When the array's
    address escapes (bare name as a call argument / assignment, or &name), the same-size 4-byte scalars that follow it
    without a gap (Ghidra local_<offset> naming) are merged into the array, so they live in frame memory as in the
    original and a callee's writes reach them. Returns the rewritten source; each merge is noted."""
    four = {'int', 'uint', 'undefined4', 'dword'}
    decl = {m.group(2): (m.group(1), m.group(3), m.group(0)) for m in re.finditer(r'^\s+(\w+)\s+(local_[0-9a-f]+)\s*(\[\d+\])?;\n', src, re.M)}
    for name, (ty, arr, line) in list(decl.items()):
        if not arr or ty not in four: continue
        if not re.search(r'[(,=]\s*%s\s*[,)]|&%s\b|=\s*%s\s*;' % (name, name, name), src): continue
        n = int(arr[1:-1]); off = int(name[6:], 16); k = n; merged = []
        while True:
            nxt = 'local_%x' % (off - 4 * k)
            if nxt not in decl or decl[nxt][1] or decl[nxt][0] not in four: break
            merged.append((nxt, k)); k += 1
        if not merged: continue
        src = src.replace(line, line.replace('[%d]' % n, '[%d]' % k), 1)
        for nm, idx in merged:
            src = src.replace(decl[nm][2], '\n', 1)   # keep the line count (trace and stale-store line numbers)
            src = re.sub(r'\b%s\b' % nm, '%s[%d]' % (name, idx), src)
        notes.append('merged split locals %s into %s[%d]' % (','.join(m for m, _ in merged), name, k))
    return src

def asm_global_types(exe, func_addr, dec_dir):
    """C types of the scalar globals this function touches, read from its machine code: operand size from
    'BYTE/WORD/DWORD PTR ds:0x..', signedness from movsx (signed) / movzx (unsigned); a plain mov leaves a 1- or
    2-byte global unsigned and a 4-byte one int. Returns ({name: T}, [notes]). Pointer-typed globals (element
    type) cannot be seen here: give them with --global."""
    import subprocess, os, glob
    out = fn_disasm(exe, func_addr, dec_dir)
    seen = {}
    lines = out.split('\n')
    def follow_sign(k, reg):
        # a plain 1/2-byte load `mov reg, [global]`: the sign shows when reg is widened later (movsx/movzx of reg)
        # within the next few instructions, before reg is written again
        for ln in lines[k + 1:k + 8]:
            m3 = re.search(r':\t[0-9a-f ]+\t(\w+)\s+([^,]+),?(.*)$', ln)
            if not m3: continue
            mn3, dst, src = m3.group(1), m3.group(2).strip(), m3.group(3).strip()
            if mn3 in ('movsx', 'movzx') and src == reg: return mn3
            if mn3 in ('cmp', 'test', 'push') or mn3.startswith('j'): continue   # read the register, do not write it (2026-11-25)
            if dst == reg or dst == ('e' + reg if len(reg) == 2 and reg[1] == 'x' else None): return None
        return None
    def float_spill(k, reg):
        slot = None
        for ln in lines[k + 1:k + 24]:
            m3 = re.search(r':\t[0-9a-f ]+\t(\w+)\s+([^,]+),?(.*)$', ln)
            if not m3: continue
            mn3, dst, src = m3.group(1), m3.group(2).strip(), m3.group(3).strip()
            if mn3 in ('call', 'ret') or mn3.startswith('j'): return False
            if slot is None:
                if mn3 == 'mov' and src == reg and re.match(r'DWORD PTR \[esp\+0x[0-9a-f]+\]$', dst): slot = dst; continue
                if dst == reg: return False
            else:
                if dst == slot and mn3.startswith('f'): return mn3[:2] != 'fi' and mn3 not in ('fst', 'fstp', 'fist', 'fistp')
                if dst == slot: return False   # slot overwritten before any x87 read
        return False
    for k, line in enumerate(lines):
        m = re.search(r':\t[0-9a-f ]+\t(\w+)\s+.*?(BYTE|WORD|DWORD|QWORD) PTR ds:0x([0-9a-f]+)', line)
        if not m:
            # indexed access to a global array: `WORD PTR [eax*2+0x4b39e0]`, `[ecx+0x4ae4a8]` (data/bss addresses only)
            m = None if os.environ.get('C2RS_NOIDX') else re.search(r':\t[0-9a-f ]+\t(\w+)\s+.*?(BYTE|WORD|DWORD) PTR \[[^\]]*\+0x((?:4[5-9a-f]|[5-9][0-9a-f])[0-9a-f]{4})\]', line)
        if not m:
            # moffs forms (opcodes a0-a3) print without a size: `mov ds:0x..,eax` / `mov ax,ds:0x..`; size = register
            m2 = re.search(r':\t[0-9a-f ]+\t(mov)\s+(?:ds:0x([0-9a-f]+),(e?[a-d]x|[a-d]l)|(e?[a-d]x|[a-d]l),ds:0x([0-9a-f]+))\s*$', line)
            if not m2: continue
            reg = m2.group(3) or m2.group(4); a = int(m2.group(2) or m2.group(5), 16)
            mn, sz = 'mov', ('DWORD' if reg.startswith('e') else 'BYTE' if reg.endswith('l') else 'WORD')
        else:
            mn, sz, a = m.group(1), m.group(2), int(m.group(3), 16)
        d = seen.setdefault(a, {'size': set(), 'sx': False, 'zx': False})
        d['size'].add({'BYTE': 1, 'WORD': 2, 'DWORD': 4, 'QWORD': 8}[sz])
        # (--width-facts, site facts v6, 2026-12-10) every access instruction: address, bytes, sign of a narrow read,
        # read / write, direct (ds:) or indexed; the width audit matches the facts' instructions against these
        mi = re.match(r'\s*([0-9a-f]+):', line)
        if mi:
            ops = line.split('\t')[-1].split(None, 1); dst = ops[1].split(',')[0] if len(ops) > 1 else ''
            memdst = 'ds:0x' in dst or ('PTR [' in dst and '+0x' in dst)
            wr = memdst and mn not in ('cmp', 'test', 'push')
            rd = not memdst or mn not in ('mov',)
            # the instruction's own sign: movsx / imul / idiv read the operand signed, movzx / mul / div unsigned
            sgn = 'sx' if mn in ('movsx', 'imul', 'idiv') else 'zx' if mn in ('movzx', 'mul', 'div') else '-'
            if mn == 'mov' and sz in ('BYTE', 'WORD') and not memdst:
                mreg = re.search(r'\tmov\s+([a-d][xlh]|[sd]i|bp),', line)
                fs = follow_sign(k, mreg.group(1)) if mreg else None
                sgn = 'sx' if fs == 'movsx' else 'zx' if fs == 'movzx' else '-'
            d.setdefault('ins', []).append((int(mi.group(1), 16), {'BYTE': 1, 'WORD': 2, 'DWORD': 4, 'QWORD': 8}[sz], sgn, wr, rd, 'ds:0x' in line))
        if mn == 'movsx': d['sx'] = True
        if mn == 'movzx': d['zx'] = True
        if mn.startswith('f') and not mn.startswith('fi') and mn not in ('fnstcw', 'fldcw', 'fnstsw', 'fstcw', 'fstsw'):
            d['flt'] = True   # an x87 float operand: the global is a float / double
        if mn == 'mov' and sz == 'DWORD' and os.environ.get('C2RS_NOSPILL') is None:
            # a dword copied through a register to a stack slot that an x87 op then reads (`mov ecx,[G]; mov [esp+X],ecx;
            # fcomp DWORD PTR [esp+X]`): the global holds an f32 bit pattern although no x87 op names it (Claude, 2026-11-18)
            mreg = re.search(r'\tmov\s+(e[a-d]x|e[sd]i|ebp),(?:DWORD PTR )?ds:0x', line)
            if mreg and float_spill(k, mreg.group(1)): d['flt'] = True; d['spill'] = True
        if mn == 'mov' and sz in ('BYTE', 'WORD'):
            # (class fix 2026-11-25: also the indexed form `mov ax,WORD PTR [eax+0x4b3460]`; 0x44c270 read a zone id
            # that way and widened it with movsx as a table index, found by the fresh-Ghidra check)
            mreg = re.search(r'\tmov\s+([a-d][xlh]|[sd]i|bp),(?:(?:BYTE|WORD) PTR )?(?:ds:0x|\[[^\]]*\+0x)', line)
            if mreg:
                fs = follow_sign(k, mreg.group(1))
                if fs == 'movsx': d['sx'] = True
                if fs == 'movzx': d['zx'] = True
    types, notes = {}, []
    asm_global_types.ins = {a: d.get('ins', []) for a, d in seen.items()}   # (--width-facts) the access instructions per global
    for a, d in sorted(seen.items()):
        if len(d['size']) != 1: notes.append('0x%x accessed with sizes %s: left to the default/--global' % (a, sorted(d['size']))); continue
        sz = d['size'].pop()
        if d['sx'] and d['zx']: notes.append('0x%x both movsx and movzx' % a)
        if sz < 4 and not d['sx'] and not d['zx']: notes.append('0x%x %d-byte, sign not seen (unsigned assumed)' % (a, sz))
        signed = d['sx'] or (sz == 4 and not d['zx'])
        if d.get('spill'): notes.append('0x%x: dword copied to a stack slot read by x87: float' % a)
        if d.get('flt') and sz in (4, 8):
            types['DAT_%08x' % a] = T('float', sz); types['_DAT_%08x' % a] = T('float', sz); continue
        # 8-byte integer globals (2026-11-24: 0x4b1918, the QPC frequency LARGE_INTEGER, read by fild qword)
        t = {(1, True): I8, (1, False): U8, (2, True): I16, (2, False): U16, (4, True): I32, (4, False): U32, (8, True): T('int', 8, True), (8, False): T('int', 8, False)}[(sz, signed)]
        types['DAT_%08x' % a] = t; types['_DAT_%08x' % a] = t
    return types, notes

def asm_fi_disps(exe, func_addr, dec_dir):
    """Class fix (2026-11-24, module 4 0x4124b0, the colour arguments read from the global 0x52fcc0 + 0x13 * 4): the memory displacements
    (`[reg+d]` -> d, `ds:a` -> a) this function's x87 integer instructions (fild, fiadd, fimul, fistp ...) use. Ghidra
    prints `(float)p[k]` both for a conversion (fild) and for a bit copy of a float field of an int-typed object (mov /
    push / fld); on this x87-only code a conversion always needs an fi* instruction, so a displacement none of them
    uses marks a bit copy."""
    import subprocess, os, glob
    out = fn_disasm(exe, func_addr, dec_dir)
    ds, fs = set(), set()
    for op in re.findall(r':\t[0-9a-f ]+\tfstp?\s+DWORD PTR (\S+)', out):   # f32 stores (the bit-store side)
        m = re.match(r'ds:0x([0-9a-f]+)$', op)
        if m: fs.add(int(m.group(1), 16)); continue
        m = re.search(r'([+-])0x([0-9a-f]+)\]$', op)
        fs.add((int(m.group(2), 16) * (1 if m.group(1) == '+' else -1)) if m else 0)
    global _FILD_QWORD
    _FILD_QWORD = bool(re.search(r'\tfild\s+QWORD PTR', out))
    # parity finding 16 (2026-12-06): every displacement an x87 float instruction (fld, fst, fadd, fcom ...) reads or writes;
    # a float field none of them uses is never converted numerically (that needs an fld of it): see Gen.floatbits
    global _FL_DISPS
    _FL_DISPS = set()
    for op in re.findall(r':\t[0-9a-f ]+\tf(?!i)\w+\s+(?:DWORD|QWORD) PTR (\S+)', out):
        m = re.match(r'ds:0x([0-9a-f]+)$', op)
        if m: _FL_DISPS.add(int(m.group(1), 16)); continue
        m = re.search(r'([+-])0x([0-9a-f]+)\]$', op)
        _FL_DISPS.add((int(m.group(2), 16) * (1 if m.group(1) == '+' else -1)) if m else 0)
    # a field copied through a register into a stack temporary that an fi* instruction then reads (`mov eax,[ebx+0x8];
    # mov [esp+0x10],eax; ... fimul DWORD PTR [esp+0x10]`, 2026-11-24 module 5 0x401000): the field's displacement counts
    # as converted too (followed within the function's linear code: register -> last field load, stack temp -> field)
    reg_d, tmp_d, via = {}, {}, set()
    for line in out.split('\n'):
        m = re.search(r':\t[0-9a-f ]+\tmov\s+(e[a-d]x|e[sd]i|ebp),DWORD PTR \[(?!esp)\w+([+-]0x[0-9a-f]+)?\]', line)
        if m: reg_d[m.group(1)] = int(m.group(2) or '0', 16); continue
        m = re.search(r':\t[0-9a-f ]+\tmov\s+DWORD PTR \[esp\+0x([0-9a-f]+)\],(e[a-d]x|e[sd]i|ebp)$', line)
        if m and m.group(2) in reg_d: tmp_d[int(m.group(1), 16)] = reg_d[m.group(2)]; continue
        m = re.search(r':\t[0-9a-f ]+\tfi\w+\s+\w+ PTR \[esp\+0x([0-9a-f]+)\]', line)
        if m and int(m.group(1), 16) in tmp_d: via.add(tmp_d[int(m.group(1), 16)])
    for op in re.findall(r':\t[0-9a-f ]+\tfi\w+\s+\w+ PTR (\S+)', out):
        m = re.match(r'ds:0x([0-9a-f]+)$', op)
        if m: ds.add(int(m.group(1), 16)); continue
        m = re.search(r'([+-])0x([0-9a-f]+)\]$', op)
        ds.add((int(m.group(2), 16) * (1 if m.group(1) == '+' else -1)) if m else 0)
    return ds | via, fs

def prologue_depth(lines):
    """(depth, ebp) of the body: register pushes, `sub esp`, `mov ebp,esp`, plus a callee-saved push MSVC deferred into
    the code (seen in another game: `push esi` at instruction 23, 2026-12-05): the first push of ebx/ebp/esi/edi not
    saved yet counts when the register is restored in an epilogue, i.e. it is in a run of pops that ends with
    `[add esp,N;] ret` (MSVC pops the deferred one first: `pop esi; pop edi; pop ebp; pop ebx; add esp,0x2d4; ret`)."""
    ops = [(m.group(1), m.group(2).strip()) for m in lines]
    epi = set()
    for i, (mn, o) in enumerate(ops):
        if mn != 'ret': continue
        j = i - 1
        if j >= 0 and ops[j][0] == 'add' and ops[j][1].startswith('esp,'): j -= 1
        while j >= 0 and ops[j][0] == 'pop': epi.add(ops[j][1]); j -= 1
    delta, ebp, saved, body_done = 0, None, set(), False
    for mn, o in ops:
        if mn == 'push' and o in ('ebx', 'ebp', 'esi', 'edi') and o not in saved and (not body_done or o in epi):
            saved.add(o); delta += 4; continue
        if body_done: continue
        if mn == 'sub' and o.startswith('esp,') and o.split(',')[1].startswith('0x'): delta += int(o.split(',')[1], 16); continue
        if mn == 'mov' and o == 'ebp,esp': ebp = -delta; continue
        body_done = True
    return delta, ebp


def asm_local_signs(exe, func_addr, dec_dir, names=frozenset()):
    """Class fix (2026-12-05, parity finding 5: a level-loader `(int)CONCAT11(hi, lo)` of two stack bytes is a
    MOVSX in the original, c2rs zero-extended it): {(entry-relative offset, size): True signed | False} of every
    `movsx|movzx r, BYTE|WORD PTR [esp+d]` (or [ebp+d]) at the body's steady stack depth - after the prologue's
    register pushes and `sub esp`. (A running esp count in address order miscounts around early-return epilogues and
    deferred cdecl `add esp`; a load inside a call's argument pushes then finds no local and changes nothing.) A slot
    loaded both ways is left out. `names`: the entry-relative offsets of the decompile's named locals (they correct
    the depth, see below). Hand-written (Claude), the sweep tools/signsweep.py uses the same rule."""
    out = fn_disasm(exe, func_addr, dec_dir)
    lines = [m for m in (re.search(r':\t[0-9a-f ]+\t(\w+)\s*(.*)$', l) for l in out.split('\n')) if m]
    delta, ebp = prologue_depth(lines)
    body, seen = delta, {}
    for m in lines:
        mn, ops = m.group(1), m.group(2).strip()
        mm = re.match(r'(?:BYTE|WORD) PTR \[(esp|ebp)([+-]0x[0-9a-f]+)?\]$', ops.split(',', 1)[1].strip()) if mn in ('movsx', 'movzx') and ',' in ops else None
        if mm:
            d = int(mm.group(2) or '0', 16)
            off = d - body if mm.group(1) == 'esp' else (d + ebp if ebp is not None else None)
            if off is not None: seen.setdefault((off, 1 if 'BYTE' in ops else 2), set()).add(mn == 'movsx')
    return {k: v.pop() for k, v in seen.items() if len(v) == 1}


def signed_concats(csrc, signs, notes):
    """`(int|uint)CONCAT11(hi, lo)` with lo a stack local (local_X / xStack_X, or element [i] of one) whose 2-byte
    slot the original loads with MOVSX becomes `(int)(short)CONCAT11(hi, lo)`: Ghidra prints both loads the same way
    (asm_local_signs). Same line count."""
    def rep(m):
        off = -int(m.group(3), 16) + int(m.group(4) or 0)
        if signs.get((off, 2)) is True:
            notes.append('CONCAT11 at stack %d sign-extended (movsx)' % off)
            return '(int)(short)CONCAT11(%s' % m.group(2)
        return m.group(0)
    # (2026-12-09, CC3A 0x4b237c: the low byte of a stack local printed with a byte cast escaped the pattern)
    return re.sub(r'\((int|uint)\)CONCAT11\(((?:[^,()]|\([^()]*\))+,\s*(?:\((?:byte|char|uchar|undefined1)\)\s*)?(?:local|[a-z]{1,3}Stack)_([0-9a-f]+)(?:\[(\d+)\])?\s*\))', rep, csrc)


def asm_param_signs(exe, func_addr, dec_dir):
    """Class fix (2026-11-24, a shadow-corner function's `(int)<param>._2_2_`): Ghidra's pieces of a parameter
    (`param_N._O_L_`, L = 1 or 2) carry no sign, but the code loads them with movsx or movzx from the stack. Follows esp
    through the function's code in address order (push / pop / sub esp / add esp; an ebp frame from `push ebp; mov ebp,
    esp`) and maps every `movsx|movzx r, BYTE|WORD PTR [esp+d]` / `[ebp+d]` to (N, O, L) of the incoming arguments
    (param_N at entry esp + 4 * N). Returns {(N, O, L): True (signed) | False}; a piece loaded both ways is left out."""
    import subprocess, os, glob
    out = fn_disasm(exe, func_addr, dec_dir)
    delta, ebp, seen = 0, None, {}
    for line in out.split('\n'):
        m = re.search(r':\t[0-9a-f ]+\t(\w+)\s*(.*)$', line)
        if not m: continue
        mn, ops = m.group(1), m.group(2).strip()
        mm = re.match(r'(?:BYTE|WORD) PTR \[(esp|ebp)([+-]0x[0-9a-f]+)?\]$', ops.split(',', 1)[1].strip()) if mn in ('movsx', 'movzx') and ',' in ops else None
        if mm:
            d = int(mm.group(2) or '0', 16)
            off = d - delta if mm.group(1) == 'esp' else (d + ebp if ebp is not None else None)   # esp is delta bytes below the entry esp
            n = 1 if 'BYTE' in ops else 2
            if off is not None and off >= 4:
                key = ((off - 4) // 4 + 1, (off - 4) % 4, n)
                seen.setdefault(key, set()).add(mn == 'movsx')
        if mn == 'push': delta += 4
        elif mn == 'pop': delta -= 4
        elif mn == 'sub' and ops.startswith('esp,'):
            v = ops.split(',')[1]
            if v.startswith('0x'): delta += int(v, 16)
        elif mn == 'add' and ops.startswith('esp,'):
            v = ops.split(',')[1]
            if v.startswith('0x'): delta -= int(v, 16)
        elif mn == 'mov' and ops == 'ebp,esp': ebp = -delta   # [ebp+d] = entry esp + d + ebp
    return {k: v.pop() for k, v in seen.items() if len(v) == 1}

def load_width_facts(opts, path):
    """--width-facts <tsv> (site facts v6, family width; independent of --site-facts, whose families stay off unless
    given): opts['wf'] = {'width': {(address, token line, rank): (kind, instruction, bytes, sign)}, 'unsure': {address:
    reason}, 'fams'}. Fail closed: a file older than v6, a malformed row, no text row for this input's hash."""
    fid = opts.get('fid', '0'); sha = hashlib.sha256(open(path, 'rb').read()).hexdigest()
    wf = {'width': {}, 'unsure': {}, 'fams': set()}; hashes = set()
    with open(opts['width_facts'], encoding='utf-8') as f:
        first = f.readline().rstrip('\n')
        if first != '#site-facts v6': raise SiteReject('format', 'header %r: --width-facts needs `#site-facts v6`' % first[:30])
        for l in f:
            if l.startswith('#') or not l.strip(): continue
            r = l.rstrip('\n').split('\t')
            if r[0] not in ('text', 'fact'): raise SiteReject('format', 'unknown row type %r' % r[0][:20])
            if len(r) < 2 or r[1] != fid: continue
            if r[0] == 'text':
                if len(r) < 5: raise SiteReject('format', 'a text row with %d fields' % len(r))
                if r[3] == 'width': wf['fams'].add('width'); hashes.add(r[2])
                continue
            if len(r) < 8: raise SiteReject('format', 'a fact row with %d fields' % len(r))
            kind, addr, src, det = r[2], r[3], r[6], r[7].split()
            if kind == 'unsure':
                if r[7].startswith('width ') and len(det) > 1: wf['unsure'][int(det[1], 16)] = r[7]
                continue
            if kind not in ('width-read', 'width-write', 'width-kept'): continue
            if src not in ('pcode', 'hand') or len(det) < 5 or det[2] not in ('sx', 'zx', '-'): raise SiteReject('format', 'a %s row with the detail %r' % (kind, r[7][:40]))
            pos = (int(det[0], 16), int(det[3]), int(det[4]))
            if pos in wf['width']: raise SiteReject('position', 'two width rows for the token %d of 0x%x on line %d' % (pos[2], pos[0], pos[1]))
            wf['width'][pos] = (kind, int(addr, 16), int(det[1]), det[2])
    wb = opts.get('width_base')   # (DM 2026-12-10, narrow line-preserving carry, 0043a880 only) explicit, never discovered
    if wb:
        bsha = hashlib.sha256(open(wb, 'rb').read()).hexdigest()
        if wf['fams'] and hashes != {bsha}: raise SiteReject('hash', 'the width text row is for another text than the base %s (%s...)' % (wb, bsha[:12]))
        bl, il = open(wb, 'rb').read().split(b'\n'), open(path, 'rb').read().split(b'\n')
        if len(bl) != len(il): raise SiteReject('carry', 'the input has %d lines, the base %s %d: not line-preserving' % (len(il), wb, len(bl)))
        wf['difflines'] = [k + 1 for k in range(len(il)) if il[k] != bl[k]]
        print('// c2rs width base: %s sha256 %s; input sha256 %s; refpatch row: %s; differing lines: %s' % (wb, bsha, sha, opts.get('width_base_row', '-'), ','.join(map(str, wf['difflines'])) or 'none'))
    elif wf['fams'] and hashes != {sha}: raise SiteReject('hash', 'the width text row is for another text than this input (%s...)' % sha[:12])
    opts['wf'] = wf


def width_audit(opts, csrc):
    """(--width-facts, site facts v6, DM 2026-12-10, reNowhere P3) Per global the asm pass sees accessed with more than
    one size: every token of it in the text has a width row; each row's instruction accesses it with the row's size (a
    narrow read with the row's sx/zx; none or unclear is a reject) and direction; every access instruction of it is
    cited by a row; a narrow store is only the printed `G = CONCATxy((cast)H, lo)` whose H = G + bytes is a width-kept
    row of that line. A global failing any of these is rejected together with every mixed-width global whose byte range
    (address .. address + widest access) overlaps its own (an overlap cluster): rejected globals keep exactly today's
    emission and are listed (stderr `c2rs width REJECT ...` and an output comment), never silently. Sets
    opts['width_site'] = {(address, line, rank): row} for the accepted globals' tokens."""
    if not opts.get('width_facts'): return
    sf = opts['wf']; ins = getattr(asm_global_types, 'ins', {})
    mixed = {a for a, l in ins.items() if len({x[1] for x in l}) > 1}
    per, pos = {}, []
    for k, v, ln in lex(csrc):
        mg = re.fullmatch(r'_?DAT_([0-9a-f]{8})', v) if k == 'id' else None
        if not mg: continue
        a = int(mg.group(1), 16); r = per.get((ln, a), 0); per[(ln, a)] = r + 1
        if a in mixed: pos.append((a, ln, r, v))
    if pos and 'width' not in sf['fams']: raise SiteReject('no text row', 'no text row of this function lists the family `width` (mixed-width globals: %s)' % ', '.join('0x%x' % a for a in sorted(mixed)))
    if sf.get('difflines'):
        # the carry rule: no differing line holds a v6 fact row of the base or a token of an audited global (a mixed-width
        # global of this function or one whose byte range meets one); else the function rejects
        aud = set(mixed)
        rngs = [(a, a + max(x[1] for x in ins[a])) for a in mixed]
        aud |= {g for g, l in ins.items() for (lo, hi) in rngs if g < hi and lo < g + max(x[1] for x in l)}
        tok = {}
        for k, v, ln in lex(csrc):
            mg = re.fullmatch(r'_?DAT_([0-9a-f]{8})', v) if k == 'id' else None
            if mg: tok.setdefault(ln, set()).add(int(mg.group(1), 16))
        # (DM 2026-12-10, CORRECT_COURSE) differing lines carry NOTHING: no fact row keyed to a differing line is applied
        # (an explicit per-line exemption driven by the differing-line set: the rows are removed before any use and
        # listed), and the emitted text of every differing line must equal the flag-off text (checked after translation)
        for ln in sf['difflines']:
            hit = tok.get(ln, set()) & aud
            if hit: raise SiteReject('carry', 'the differing line %d holds the audited global(s) %s' % (ln, ', '.join('0x%x' % g for g in sorted(hit))))
        dl = set(sf['difflines'])
        for k in sorted(k for k in sf['width'] if k[1] in dl):
            f = sf['width'].pop(k)
            print('// c2rs width carry: not applied (differing line): line %d, 0x%x token %d, %s %d bytes at 0x%x' % (k[1], k[0], k[2], f[0][6:], f[2], f[1]))
        opts['width_carry_lines'] = sorted(dl)
    def kept_ok(a, ia):   # the instruction stores the bytes just below a and touches nothing of a
        return not [x for x in ins.get(a, []) if x[0] == ia] and any(x[0] == ia and x[3] and g + x[1] == a for g, l in ins.items() for x in l)
    site, bad = {}, {}
    def no(a, msg): bad.setdefault(a, []).append(msg)
    for a, ln, r, v in pos:
        f = sf['width'].get((a, ln, r))
        if f is None:
            no(a, '(unsure) ' + sf['unsure'][a] if a in sf['unsure'] else '(position) no width row for the token %d of %s on line %d' % (r, v, ln)); continue
        kind, ia, b, sg = f
        if kind == 'width-kept':
            if not kept_ok(a, ia): no(a, '(disagreement) the width-kept row of %s line %d cites 0x%x, which does not store the bytes below it' % (v, ln, ia))
            else: site[(a, ln, r)] = f
            continue
        acc = [x for x in ins.get(a, []) if x[0] == ia]
        if not acc: no(a, '(disagreement) the %s row of %s line %d cites 0x%x, which does not access 0x%x' % (kind, v, ln, ia, a)); continue
        x = acc[0]
        if x[1] != b: no(a, '(disagreement) the %s row of %s line %d says %d bytes, the instruction at 0x%x %d' % (kind, v, ln, b, ia, x[1])); continue
        if (kind == 'width-write' and not x[3]) or (kind == 'width-read' and not x[4]): no(a, '(disagreement) the %s row of %s line %d: the instruction at 0x%x does not %s it' % (kind, v, ln, ia, 'write' if kind == 'width-write' else 'read')); continue
        if kind == 'width-read' and b < 4:
            if sg == '-' or x[2] == '-': no(a, '(sign) the %d-byte read of %s line %d (0x%x) has no sign (row %s, asm %s)' % (b, v, ln, ia, sg, x[2])); continue
            if sg != x[2]: no(a, '(disagreement) the %d-byte read of %s line %d: row %s, asm %s at 0x%x' % (b, v, ln, sg, x[2], ia)); continue
        site[(a, ln, r)] = f
    printed = {p[0] for p in pos}
    for a in sorted(printed):
        cited = {f[1] for (g, _, _), f in sf['width'].items() if g == a}
        for x in ins[a]:
            if x[0] not in cited: no(a, '(uncited) the instruction at 0x%x (%d bytes) accesses 0x%x; no width row cites it' % (x[0], x[1], a))
    lines = csrc.split('\n')
    for (a, ln, r), f in sorted(site.items()):
        if f[0] != 'width-write': continue
        t = opts['globals'].get('DAT_%08x' % a, I32)
        if f[2] >= t.size: continue
        m = re.match(r'\s*_?DAT_%08x\s*=\s*CONCAT(\d)(\d)\(\s*(?:\(\w+\)\s*)?_?DAT_%08x\s*,' % (a, a + f[2]), lines[ln - 1])
        kf = sf['width'].get((a + f[2], ln, 0))
        if not (m and int(m.group(2)) == f[2] and int(m.group(1)) + int(m.group(2)) == t.size and kf and kf[0] == 'width-kept' and kf[1] == f[1] and kept_ok(a + f[2], f[1])):
            no(a, '(store-width) line %d stores %d bytes of 0x%x (instruction 0x%x) where the text prints %d, not as the unchanged upper bytes plus a new low part' % (ln, f[2], a, f[1], t.size))
    # overlap clusters: a rejected global rejects every printed mixed-width global whose byte range meets its own
    rng = {a: (a, a + max(x[1] for x in ins[a])) for a in printed}
    rej = set(bad); grow = True
    while grow:
        grow = False
        for a in printed - rej:
            if any(rng[a][0] < rng[b][1] and rng[b][0] < rng[a][1] for b in rej):
                no(a, '(overlap) its bytes 0x%x..0x%x meet a rejected global' % rng[a]); rej.add(a); grow = True
    opts['width_site'] = {k: f for k, f in site.items() if k[0] not in rej}
    opts['width_rej'] = {a: bad[a] for a in sorted(rej)}
    for a in sorted(rej):
        msg = 'c2rs width REJECT %s 0x%x: %s' % (opts.get('fid'), a, ' | '.join(dict.fromkeys(bad[a]))[:600])
        sys.stderr.write(msg + '\n'); print('// ' + msg)
    for (a, ln, r), f in sorted(opts['width_site'].items()):
        print('// c2rs width: 0x%x line %d token %d: %s %d bytes %s at 0x%x' % (a, ln, r, f[0][6:], f[2], f[3], f[1]))


def asm_float_consts(exe, func_addr, dec_dir):
    """Values of the f32 / f64 constants this function's x87 instructions read from the exe's data (fld / fmul / fadd /
    fcomp ... DWORD|QWORD PTR ds:addr inside .rdata / .data): the exact values of the decompile's float literals."""
    import subprocess, os, glob
    out = fn_disasm(exe, func_addr, dec_dir)
    d = open(exe, 'rb').read()
    vals = set()
    for mn, sz, a in re.findall(r':\t[0-9a-f ]+\t(f\w+)\s+(DWORD|QWORD) PTR ds:0x([0-9a-f]+)', out):
        if mn.startswith('fi'): continue
        a = int(a, 16)
        if 0x45c000 <= a < 0x45c000 + 0x12e7: off = a - 0x45c000 + 0x5a800
        elif 0x45e000 <= a < 0x45e000 + 0x53a00: off = a - 0x45e000 + 0x5bc00
        else: continue
        vals.add(struct.unpack_from('<f', d, off)[0] if sz == 'DWORD' else struct.unpack_from('<d', d, off)[0])
    # float bit patterns stored as integer immediates (`mov DWORD PTR [x],0xc1200000` = -10.0; module 4, 0x40be10): a
    # literal of the decompile may be one of them (only normal, finite values with few mantissa bits)
    # also pushed immediates (module 4: GL arguments `push 0x46240400` = 10497.0f GL_REPEAT), and an immediate as the high
    # word of a double whose low word is 0 (`push 0x40790000; push 0` = 400.0)
    for imm in re.findall(r'\t(?:mov\s+(?:DWORD PTR [^,]+|e[a-ds][xip]),|push\s+)0x([0-9a-f]{8})\b', out):
        w = int(imm, 16)
        if w & 0xff == 0:
            v = struct.unpack('<f', struct.pack('<I', w))[0]
            if v == v and v not in (float('inf'), float('-inf')) and 1e-30 < abs(v) < 1e30: vals.add(v)
        dv = struct.unpack('<d', struct.pack('<Q', w << 32))[0]
        if dv == dv and dv not in (float('inf'), float('-inf')) and 1e-30 < abs(dv) < 1e30 and w & 0xffff == 0: vals.add(dv)
    return sorted(vals)

def to_lists(x):
    """the parser builds statement lists as Python lists already; tuples stay tuples (copy for in-place edits)"""
    if isinstance(x, list): return [to_lists(y) for y in x]
    if isinstance(x, tuple): return tuple(to_lists(y) for y in x)
    return x

def strip_labels(x):
    """labels with no goto left (all resolved) are dropped"""
    if isinstance(x, list): return [strip_labels(y) for y in x if not (isinstance(y, tuple) and y and y[0] == 'label')]
    if isinstance(x, tuple): return tuple(strip_labels(y) for y in x)
    return x

def contains_goto(x, name):
    if isinstance(x, tuple):
        if len(x) == 2 and x[0] == 'goto' and x[1] == name: return True
        return any(contains_goto(y, name) for y in x)
    if isinstance(x, list): return any(contains_goto(y, name) for y in x)
    return False

def forward_gotos(stmts, whole):
    """Forward gotos to a label in the same statement list become `break 'label` out of a labeled block that runs
    from the first statement containing such a goto up to the label - only when EVERY goto to that label lies inside
    those statements (checked against the whole function). Applied to every statement list, innermost first."""
    def rec(x):
        if isinstance(x, tuple): return tuple(rec(y) for y in x)
        if isinstance(x, list): return forward_gotos(x, whole)
        return x
    stmts = [rec(st) for st in stmts]
    changed = True
    while changed:
        changed = False
        for i, st in enumerate(stmts):
            if not (isinstance(st, tuple) and st[0] == 'label'): continue
            name = st[1]
            js = [j for j in range(i) if contains_goto(stmts[j], name)]
            total = count_gotos(whole, name)
            inside = sum(count_gotos(stmts[j], name) for j in range(i))
            if not js or inside != total: continue
            j = js[0]
            body = [replace_goto(y, name) for y in stmts[j:i]]
            stmts = stmts[:j] + [('lblock', "'" + name, body)] + stmts[i + 1:]
            changed = True
            break
    return stmts

def count_gotos(x, name):
    if isinstance(x, tuple):
        if len(x) == 2 and x[0] == 'goto' and x[1] == name: return 1
        return sum(count_gotos(y, name) for y in x)
    if isinstance(x, list): return sum(count_gotos(y, name) for y in x)
    return 0

def replace_goto(x, name):
    if isinstance(x, tuple):
        if len(x) == 2 and x[0] == 'goto' and x[1] == name: return ('break', "'" + name)
        return tuple(replace_goto(y, name) for y in x)
    if isinstance(x, list): return [replace_goto(y, name) for y in x]
    return x

def gen_call_entry(addr, dec_dir):
    import os
    here = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'c2rs_in', addr + '.c')   # prepared input wins
    d3 = os.environ.get('C2RS_DEC3')   # module 4 (render_gen.sh): the re-decompile's signatures win where it has the callee
    d3fns = os.environ.get('C2RS_DEC3_FNS', '').split()   # only the functions the caller takes from the re-decompile
    if not os.path.exists(here) and d3 and addr in d3fns and os.path.exists('%s/%s.c' % (d3, addr)): here = '%s/%s.c' % (d3, addr)
    src = open(here if os.path.exists(here) else '%s/%s.c' % (dec_dir, addr)).read()
    toks = lex(src); p = P(toks)
    rt = p.ctype(); p.nx(); p.eat('(')
    ps = []
    while not p.at(')'):
        if p.at('void') and p.peek(1)[1] == ')': p.nx(); break
        t = p.ctype(); p.nx(); ps.append(t)
        if p.at(','): p.nx()
    cty = lambda t: 'uint' if t.kind == 'ptr' else ('float' if t.size == 4 else 'double') if t.kind == 'float' else {'i32': 'int', 'u32': 'uint', 'i16': 'short', 'u16': 'ushort', 'i8': 'char', 'u8': 'byte', 'i64': 'longlong', 'u64': 'ulonglong'}[t.rust()]
    tmpl = 'crate::gen::f_%s(mem, sim, out%s)' % (addr, ''.join(', {%d}' % i for i in range(len(ps))))
    return (tmpl, [cty(t) for t in ps], None if rt.kind == 'void' else cty(rt))

def ends_in_jump(stmts):
    """The statement list ends in an unconditional goto/return/break/continue (code after it is unreachable)."""
    return bool(stmts) and isinstance(stmts[-1], tuple) and stmts[-1][0] in ('goto', 'return', 'break', 'continue')

def breaks_reach(copy, dest_path):
    """Every labeled `break 'L` in copy targets a labeled block defined inside copy or enclosing the destination
    (dest_path: the goto's path); else the copy would break to a block it is not in."""
    r = repr(copy)
    need = set(re.findall(r"\('break', \"('\w+)\"\)", r))
    have = set(re.findall(r"\('lblock', \"('\w+)\"", r))
    for st in dest_path:
        if st[0] == 'field' and st[1][0] == 'lblock': have.add(st[1][1])
        if st[0] == 'field' and st[1][0] in ('while', 'do', 'for'):
            lab = st[1][-1] if st[1][0] != 'for' else st[1][5]
            if isinstance(lab, str): have.add(lab)
    return need <= have

def tail_dup(body):
    """Gotos into another branch: if the goto and the label's block both end their branches (nothing follows them up
    to their common enclosing statement, and only if/else and plain blocks lie on both paths), replacing the goto by a
    copy of the statements after the label is exact. Applied until nothing changes; returns the new body."""
    def paths(x, target, path, out):
        # path: list of (list_obj_id, list, index) from the root
        if isinstance(x, list):
            for i, st in enumerate(x):
                p2 = path + [(x, i)]
                if st == target or (isinstance(st, tuple) and st == target): out.append(p2)
                walk_stmt(st, target, p2, out)
    def walk_stmt(st, target, path, out):
        if not isinstance(st, tuple): return
        for k, y in enumerate(st):
            if isinstance(y, list): paths(y, target, path + [('field', st, k)], out)
    def check(path):
        # every list position on the path must be the last element; enclosing statements only if/block/lblock
        for j, step in enumerate(path):
            if step[0] == 'field':
                st = step[1]
                if st[0] not in ('if', 'block', 'lblock'): return False
                continue
            lst, i = step
            last = len(lst) - 1
            # trailing labels with no code after them do not count
            while last > i and isinstance(lst[last], tuple) and lst[last][0] == 'label': last -= 1
            if i != last: return False
        return True
    changed = True
    while changed:
        changed = False
        labels = set(re.findall(r"\('label', '(\w+)'\)", repr(body)))
        for name in sorted(labels):
            gl = []; paths(body, ('label', name), [], gl)
            gg = []; paths(body, ('goto', name), [], gg)
            if len(gl) != 1 or not gg: continue
            lp = gl[0]
            llist, li = lp[-1]
            # terminated continuation: collected outward from the label through if/block statements only, it ends in
            # an unconditional goto/return (nothing after it is reachable) and has no break/continue: then ANY goto to
            # the label may be replaced by the copy (exact; the copy's own goto is resolved in a later round)
            tcopy = []
            for st in reversed(lp):
                if st[0] == 'field':
                    if st[1][0] not in ('if', 'block', 'lblock'): break
                    continue
                lst, i = st
                tcopy += strip_labels([c for c in lst[i + 1:] if not (isinstance(c, tuple) and c[0] == 'label')])
                if ends_in_jump(tcopy): break
            def breakable(path):   # the innermost loop or switch on a path (what an unlabeled break leaves)
                for st in reversed(path):
                    if st[0] == 'field' and st[1][0] in ('while', 'do', 'for', 'switch'): return st[1]
                return None
            # a continuation ending in the switch's own `break` is also exact when every goto lies in the SAME switch
            # with no loop in between (the break then leaves the same switch), e.g. shared case tails
            sw = breakable(lp)
            brk_ok = (bool(tcopy) and tcopy[-1] == ('break', None) and sw is not None and sw[0] == 'switch'
                      and all(breakable(gp) is sw for gp in gg)
                      and not re.search(r"\('(break|continue)'", repr(tcopy[:-1])))
            if (tcopy and (tcopy[-1][0] in ('goto', 'return') or brk_ok) and "('goto', '%s')" % name not in repr(tcopy)
                    and (brk_ok or not re.search(r"\('(break|continue)'", repr(tcopy)))
                    and not any(isinstance(c, tuple) and c[0] == 'label' for c in tcopy)):
                if all(breaks_reach(tcopy, gp) for gp in gg):
                    for gp in gg:
                        glist, gi = gp[-1]
                        glist[gi:gi + 1] = [('block', [c for c in tcopy])]
                    changed = True
                    break
            for gp in gg:
                # common prefix (the shared enclosing statement must be an if)
                n = 0
                while n < min(len(gp), len(lp)) and gp[n][0] is lp[n][0] and gp[n][1] is lp[n][1] if gp[n][0] != 'field' else False: n += 1
                n = 0
                while n < min(len(gp), len(lp)):
                    a, b = gp[n], lp[n]
                    if a[0] == 'field' and b[0] == 'field':
                        if a[1] is b[1] and a[2] == b[2]: n += 1; continue
                        break
                    if a[0] == 'field' or b[0] == 'field': break
                    if a[0] is b[0] and a[1] == b[1]: n += 1; continue
                    break
                # sibling case: the goto lies in an EARLIER statement of the same list than the one holding the
                # label: wrap the statements from the goto's one through the label's one in a labeled block; the goto
                # becomes the label's continuation up to the end of that statement + break (exact, loop-free path)
                if (n < len(gp) and n < len(lp) and gp[n][0] != 'field' and lp[n][0] != 'field' and gp[n][0] is lp[n][0]
                        and gp[n][1] < lp[n][1]):
                    if any(st[0] == 'field' and st[1][0] not in ('if', 'block', 'lblock') for st in lp[n + 1:]): continue
                    copy = []
                    for st in reversed(lp[n + 1:]):
                        if st[0] == 'field': continue
                        if ends_in_jump(copy): break   # the rest is unreachable from the label
                        lst, i = st
                        copy += strip_labels([c for c in lst[i + 1:] if not (isinstance(c, tuple) and c[0] == 'label')])
                    if "('goto', '%s')" % name in repr(copy): continue
                    loops_between = any(st[0] == 'field' and st[1][0] in ('while', 'do', 'for') for st in gp[n + 1:])
                    if loops_between and re.search(r"\('(break|continue)'", repr(copy)): continue
                    if not breaks_reach(copy, gp): continue
                    tail_dup.k = getattr(tail_dup, 'k', 0) + 1
                    lab = "'td%d" % tail_dup.k
                    glist, gi = gp[-1]
                    glist[gi:gi + 1] = [('block', copy + [('break', lab)])]
                    top, j, k2 = gp[n][0], gp[n][1], lp[n][1]
                    top[j:k2 + 1] = [('lblock', lab, top[j:k2 + 1])]
                    changed = True
                    break
                # the divergence must be inside the same statement (two different fields of one if)
                if n == 0 or not (gp[n][0] == 'field' and lp[n][0] == 'field' and gp[n][1] is lp[n][1] and gp[n][1][0] == 'if'):
                    continue
                # the copy is the label's continuation up to the end of its branch of the common if: the rest of
                # each enclosing statement list from the label outwards; no loop may lie on the label's path
                if any(st[0] == 'field' and st[1][0] not in ('if', 'block', 'lblock') for st in lp[n:]): continue
                copy = []
                for st in reversed(lp[n:]):
                    if st[0] == 'field': continue
                    if ends_in_jump(copy): break   # the rest is unreachable from the label
                    lst, i = st
                    copy += strip_labels([c for c in lst[i + 1:] if not (isinstance(c, tuple) and c[0] == 'label')])
                if "('goto', '%s')" % name in repr(copy): continue
                glist, gi = gp[-1]
                if not breaks_reach(copy, gp): continue
                if check(gp[n:]):
                    glist[gi:gi + 1] = [('block', [c for c in copy])]
                    changed = True
                    break
                # the goto is not at the end of its branch: wrap that branch of the common if in a labeled block,
                # the goto becomes the copy + break out of it (exact: the goto skips the rest of the branch). Not when
                # the copy has break/continue and loops lie between the branch and the goto.
                loops_between = any(st[0] == 'field' and st[1][0] in ('while', 'do', 'for') for st in gp[n:])
                if loops_between and re.search(r"\('(break|continue)'", repr(copy)): continue
                tail_dup.k = getattr(tail_dup, 'k', 0) + 1
                lab = "'td%d" % tail_dup.k
                glist[gi:gi + 1] = [('block', [c for c in copy] + [('break', lab)])]
                branch = gp[n][1][gp[n][2]]
                branch[:] = [('lblock', lab, branch[:])]
                changed = True
                break
            if changed: break
    return body

def nan_map(toks, opts):
    """input relational operator ordinal -> 'T' / 'F' (x87 NaN result), from --nan (aligned by operator order with the
    input, or through --nanbase when reference patches changed the input) or a --nanclass override; a mismatch stops"""
    ops = rel_ops(toks)
    out = nan_map_base(toks, ops, opts)
    # --nanclass N=C,...: the class of operator N where the decompile has none (a compare a reference patch added: it
    # takes the class of the original compare it mirrors); a class the decompile already gives must not be overridden
    for item in filter(None, opts.get('nanclass', '').split(',')):
        n, c = item.split('='); n = int(n)
        if out.get(n) in ('T', 'F'): raise SyntaxError('--nanclass %s: operator %d already has class %s' % (item, n, out[n]))
        if c not in ('T', 'F') or n >= len(ops): raise SyntaxError('--nanclass %s: bad entry' % item)
        out[n] = c
    return out


def nan_map_base(toks, ops, opts):
    if not opts.get('nan'): return {}
    nt = lex(open(opts['nan']).read()); ncls = nan_classes(nt)
    if rel_ops(nt) == ops: return dict(enumerate(ncls))
    if not opts.get('nanbase'): raise SyntaxError('the NaN decompile does not line up with the input (operators %d / %d)' % (len(rel_ops(nt)), len(ops)))
    bt = lex(open(opts['nanbase']).read())
    if rel_ops(bt) != rel_ops(nt): raise SyntaxError('the NaN decompile does not line up with the base decompile')
    import difflib
    key = lambda tk: [(k, v) for k, v, _ in tk]
    bord = {n: i for i, n in enumerate(n for n, (k, v, _) in enumerate(bt) if k == 'op' and v in REL_OPS)}
    iord = {n: i for i, n in enumerate(n for n, (k, v, _) in enumerate(toks) if k == 'op' and v in REL_OPS)}
    out = {}
    for tag, i1, i2, j1, j2 in difflib.SequenceMatcher(None, key(toks), key(bt), autojunk=False).get_opcodes():
        if tag == 'equal':
            for d in range(i2 - i1):
                if i1 + d in iord: out[iord[i1 + d]] = ncls[bord[j1 + d]]
    return out   # operators the reference patches added have no class (a float one stops the translation)


def translate(src, opts):
    toks = lex(src)
    opts['nancls'] = nan_map(toks, opts)
    p = P(toks)
    # skip anything before the function (comments already gone)
    name, rt, params, decls, body = p.func()
    if opts.get('signature'):
        params = [(pn, parse_ctype(t)) for (pn, _), t in zip(params, opts['signature'])]
    # `_param_N`: Ghidra's 32-bit view of the stack slot of a narrow parameter param_N. A 32-bit local initialised from
    # the parameter; refused when param_N is read after the first write to _param_N (the two would diverge)
    rb = repr(body)
    for pn, pt in params:
        wide = '_' + pn
        if "('id', '%s')" % wide not in rb: continue
        state = {'written': False}
        def walk(x):   # textual evaluation order: an assignment's right side before its target
            if isinstance(x, list):
                for y in x: walk(y)
                return
            if not isinstance(x, tuple) or not x: return
            if x[0] == 'asg':
                walk(x[3])
                if x[2] == ('id', wide): state['written'] = True
                else: walk(x[2])
                return
            if x[0] == 'id' and len(x) == 2 and x[1] == pn and state['written']:
                raise SyntaxError('%s read after a write to %s' % (pn, wide))
            for y in x[1:]: walk(y)
        walk(body)
        decls = list(decls) + [(wide, parse_ctype('uint'), None)]
        q = P(lex('%s = (uint)%s;' % (wide, pn)))
        body = [q.stmt()] + list(body)
    # lint: `ptrvar = DAT_x + n` (or - n) where DAT_x has no explicit pointer type: the decompile scales n by DAT_x's
    # element size, an int-typed global would add bytes (silently wrong). Requires --global DAT_x=T *.
    # sign of narrow globals the asm gives no evidence for (no movsx/movzx): Ghidra's own type shows in comparisons;
    # `DAT_x == -1` / `DAT_x < 0` (a negative constant) means Ghidra typed it signed (`cmp bl,0xff` in the asm)
    def negconst(e): return e[0] == 'un' and e[1] == '-' and e[2][0] == 'num'
    def signscan(x):
        if isinstance(x, list):
            for y in x: signscan(y)
            return
        if not isinstance(x, tuple) or not x: return
        if x[0] == 'bin' and x[1] in ('==', '!=', '<', '>', '<=', '>='):
            for a, b in ((x[2], x[3]), (x[3], x[2])):
                if a[0] == 'id' and a[1].lstrip('_') in opts.get('sign_unknown', ()) and (negconst(b) or (b[0] == 'num' and b[1] == 0 and x[1] in ('<', '>=') and a is x[2])):
                    t = opts['globals'].get(a[1])
                    if t is not None and t.kind == 'int' and not t.signed and t.size < 4:
                        opts['globals'][a[1]] = T('int', t.size, True)
        # `DAT_x = (short)expr` / `(char)expr`: Ghidra's type of x is signed (the asm may keep the value in a register
        # and sign-extend it there, never loading x, e.g. 0x4312c0 and the global 0x4b394e)
        if x[0] == 'asg' and x[1] == '=' and x[2][0] == 'id' and x[2][1].lstrip('_') in opts.get('sign_unknown', ()) and x[3][0] == 'cast':
            ct = x[3][1]; t = opts['globals'].get(x[2][1])
            if t is not None and t.kind == 'int' and t.size < 4 and ct.kind == 'int' and ct.size == t.size and ct.signed != t.signed:
                opts['globals'][x[2][1]] = T('int', t.size, ct.signed)
        for y in x[1:]: signscan(y)
    signscan(body)
    explicit = opts.get('explicit', set(opts['globals']))   # types given with --global (an int where the offset is in bytes)
    ptrvars = {n for n, t, *_ in list(decls) + [(pn, pt) for pn, pt in params] if t.kind == 'ptr'}
    def lint(x):
        if isinstance(x, list):
            for y in x: lint(y)
            return
        if not isinstance(x, tuple) or not x: return
        if x[0] == 'asg' and x[1] == '=' and x[2][0] == 'id' and x[2][1] in ptrvars:
            r = x[3]
            while r[0] == 'cast': r = r[2]
            # (2026-11-24) the decompiler's own type of the global in this function (--ghidra-types) settles the scaling
            # too: a pointer type scales, an integer type is a byte offset
            if r[0] == 'bin' and r[1] in '+-' and r[2][0] == 'id' and re.match(r'_?DAT_', r[2][1]) and r[2][1] not in explicit \
                    and r[2][1] not in opts.get('gtyped', ()):
                raise SyntaxError('pointer arithmetic on %s (assigned to %s): give --global %s=T * (or =int for byte offsets), checked against the asm' % (r[2][1], x[2][1], r[2][1]))
        for y in x[1:]: lint(y)
    lint(body)
    body = forward_gotos(body, body)
    body = tail_dup(to_lists(body))
    body = forward_gotos(body, body)
    left = sorted(set(re.findall(r"\('goto', '(\w+)'\)", repr(body))))
    if left: raise SyntaxError('gotos the tool cannot resolve (restructure by hand): ' + ', '.join(left))
    if "('label'" in repr(body): body = strip_labels(body)
    g = Gen(name, rt, params, decls, opts)
    fname = opts.get('name') or 'f_' + name.split('_')[-1]
    return g.generate(fname, body)

PRELUDE = '''// Helpers of the generated code (c2rs): C division and remainder on 32-bit x86 (truncating; a division by zero
// would trap in the original and gives 0 here).
#[inline] pub fn c_div_i32(a: i32, b: i32) -> i32 { if b == 0 { 0 } else { a.wrapping_div(b) } }
#[inline] pub fn c_rem_i32(a: i32, b: i32) -> i32 { if b == 0 { 0 } else { a.wrapping_rem(b) } }
#[inline] pub fn c_div_u32(a: u32, b: u32) -> u32 { if b == 0 { 0 } else { a / b } }
#[inline] pub fn c_rem_u32(a: u32, b: u32) -> u32 { if b == 0 { 0 } else { a % b } }
/// The scratch stack of the generated code's locals (the original's stack frames): it grows down from
/// SCRATCH + 0x10000; the harness maps SCRATCH .. SCRATCH + 0x10000.
thread_local!(static SP: std::cell::Cell<u32> = std::cell::Cell::new(crate::anim::SCRATCH.wrapping_add(0x10000)));
pub struct Frame(pub u32, u32);
impl Frame { pub fn new(size: u32) -> Frame { let b = SP.with(|s| { let v = s.get().wrapping_sub(size); s.set(v); v }); Frame(b, size) } }
impl Drop for Frame { fn drop(&mut self) { SP.with(|s| s.set(s.get().wrapping_add(self.1))); } }
/// Call stack of generated functions (diagnostics: names the innermost running function for MEMWATCH, WRITELOG and
/// the reader check; hand-written prelude).
thread_local! { pub static CALLS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// per CALLS entry: TR_SEQ at the call's entry (a trace entry newer than it was made by this call; the taint check)
thread_local! { pub static CALL_SEQ: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) }; }
pub struct Enter;
/// per CALLS entry under the memory hooks: a unique call-instance id (stampwatch: "own store in this call"; TR_SEQ does not
/// advance in functions generated without trace lines). Hand-written, 2026-12-15.
thread_local! { pub static CALL_ID: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) }; }
thread_local! { static NEXT_CALL_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(1) }; }
/// CALL_SEQ / CALLS length mismatches seen under the memory hooks (DM 2026-12-15: must stay 0 in a parity pass; rplay
/// prints it at the end, non-zero = STOP). Hand-written (FINDINGS P7 hand edit in the generated tree's prelude).
pub static CALLSEQ_MISMATCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Harness aid: when Some, the number of entries of each generated function.
thread_local! { pub static ENTRIES: std::cell::RefCell<Option<std::collections::HashMap<u32, u32>>> = const { std::cell::RefCell::new(None) }; }
/// the innermost running generated function of the game thread, for a watchdog thread (BBLIT probe.c WATCH; 0 = none)
pub static NOW_FN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// BBLIT probe.c frametick marks: the logic tick 0x4065e0's entry / exit (ns on a process clock), 0 = not yet
pub static FT0: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static FT1: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// the pacer 0x406ee0's last exit (BBLIT bb_pacer_exit_ts) and the host's check run at its entry (probe.c on_pacer)
pub static PACER_EXIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static PACER_HOOK: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();
/// set at the pacer's entry, taken by its first clock read (the host's pre-hook point: BBLIT pacer.c on_pacer)
pub static PACER_FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// nanoseconds since the first call (the marks' clock)
pub fn mark_ns() -> u64 { static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new(); T0.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64 }
impl Enter { #[inline] pub fn new(f: u32) -> Enter {
    CALLS.with(|c| c.borrow_mut().push(f)); if crate::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { let n = CALLS.with(|c| c.borrow().len()); CALL_SEQ.with(|c| { let mut c = c.borrow_mut(); c.push(TR_SEQ.load(std::sync::atomic::Ordering::Relaxed)); if c.len() != n { CALLSEQ_MISMATCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed); } }); if crate::stampwatch::armed() { CALL_ID.with(|c| c.borrow_mut().push(NEXT_CALL_ID.with(|x| { let v = x.get(); x.set(v + 1); v }))); } }   // taint check only (DIAG; advisor 2026-12-09: no per-call work in a player build)
    // the per-function entry counter (ENTRIES; next-binary item 12, perf04 2026-12-18): until now this call sat inside the comment
    // above, so the counter never counted; diagnostic runs only (memory hooks on), no per-call work in a player build
    if crate::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { ENTRIES.with(|e| if let Some(m) = e.borrow_mut().as_mut() { *m.entry(f).or_insert(0) += 1; }); }
    NOW_FN.store(f, std::sync::atomic::Ordering::Relaxed);
    // BBLIT's marks: the logic tick as the main loop 0x405950 calls it (not its nested calls during a load); the pacer's
    // entry runs the STALL check (PACER_HOOK)
    if f == 0x4065e0 && CALLS.with(|c| { let c = c.borrow(); c.len() >= 2 && c[c.len() - 2] == 0x405950 }) { FT0.store(mark_ns(), std::sync::atomic::Ordering::Relaxed); }
    if f == 0x406ee0 { PACER_FRESH.store(true, std::sync::atomic::Ordering::Relaxed); if let Some(h) = PACER_HOOK.get() { h(); } }
    Enter } }
impl Drop for Enter { #[inline] fn drop(&mut self) { if crate::mem::MEM_HOOKS.load(std::sync::atomic::Ordering::Relaxed) { let n = CALLS.with(|c| c.borrow().len()); CALL_SEQ.with(|c| { let mut c = c.borrow_mut(); if c.len() == n { c.pop(); } else { CALLSEQ_MISMATCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed); } }); if crate::stampwatch::armed() { CALL_ID.with(|c| { let mut c = c.borrow_mut(); if c.len() == n { c.pop(); } }); } } CALLS.with(|c| { let mut c = c.borrow_mut(); let f = c.pop();
    if f == Some(0x4065e0) && c.last() == Some(&0x405950) { FT1.store(mark_ns(), std::sync::atomic::Ordering::Relaxed); }
    if f == Some(0x406ee0) { PACER_EXIT.store(mark_ns(), std::sync::atomic::Ordering::Relaxed); }
    NOW_FN.store(c.last().copied().unwrap_or(0), std::sync::atomic::Ordering::Relaxed); }); } }
/// the innermost running generated function of this thread, lock-free (thread-local CALLS only; stampwatch hot path,
/// DM 2026-12-15). where_now() adds the traced line under the TRACE mutex.
#[inline] pub fn current_fn() -> u32 { CALLS.with(|c| c.borrow().last().copied().unwrap_or(0)) }
/// (innermost running generated function, its C line if that function is built with --trace 1, else 0).
pub fn where_now() -> (u32, u32) {
    let f = CALLS.with(|c| c.borrow().last().copied().unwrap_or(0));
    let l = TRACE.lock().ok().and_then(|t| t.last().copied()).filter(|e| e.0 == f).map(|e| e.1).unwrap_or(0);
    (f, l)
}
/// Path trace of generated code built with `--trace 1` (debugging only): (function address, C input line).
pub static TRACE: std::sync::Mutex<Vec<(u32, u32)>> = std::sync::Mutex::new(Vec::new());
/// A new frame: zeroed (the port's defined value for locals the C code reads before writing); with stale tracking on,
/// its bytes count as uninitialised until written (crate::taint::UNINIT; the fill itself is quiet: not a copy).
pub fn frame_enter(mem: &mut Mem, base: u32, size: u32) {
    let v = frame_fill();
    { let _q = crate::taint::Quiet::new(); for i in 0..size { mem.set_u8(base + i, v); } }
    crate::taint::frame_entered(base, size);
}
/// FRAMEFILL=<hex byte> (parity differential fill pass, 2026-12-07; DIAG): the value new frames are filled with instead of
/// 0. A port run with another fill that hashes differently has read an uninitialised frame byte into game state.
#[inline] pub fn frame_fill() -> u8 {
    static V: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *V.get_or_init(|| crate::env_var!("FRAMEFILL").ok().and_then(|s| u8::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0))
}
/// Coverage: every (function, C line) executed so far (functions generated with `--trace 1`).
pub static COVER: std::sync::Mutex<Option<std::collections::HashSet<(u32, u32)>>> = std::sync::Mutex::new(None);
/// the number of trace entries ever made (TRACE itself is cut back; the taint check keys a line execution by this)
pub static TR_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[inline] pub fn tr(f: u32, l: u32) {
    TR_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut t) = TRACE.lock() { if t.len() > 1 << 22 { let k = t.len() - 1024; t.drain(..k); } t.push((f, l)); }
    if let Ok(mut c) = COVER.lock() { c.get_or_insert_with(Default::default).insert((f, l)); }
}
/// Writes the coverage set to `path` (one "function line" per row, hex function, decimal line).
pub fn cover_dump(path: &str) {
    let c = COVER.lock().unwrap();
    let mut v: Vec<_> = c.as_ref().map(|s| s.iter().copied().collect()).unwrap_or_default(); v.sort();
    let txt: String = v.iter().map(|(f, l)| format!("{f:08x} {l}\n")).collect();
    std::fs::write(path, txt).expect("cover dump");
}
/// float -> integer as the exe does it (__ftol: fistp qword with truncation, the low 32 bits); NaN or outside the
/// 64-bit range gives the integer indefinite 0x8000000000000000, whose low 32 bits are 0.
/// x87 compare (fcom, fnstsw, test ah + jcc): op 0 <, 1 >, 2 <=, 3 >=, 4 ==, 5 !=; on an unordered (NaN) operand the
/// result the original's flag test gives (`nan`, from the decompile with the NaN terms kept)
#[inline] pub fn c_fcmp(a: f64, b: f64, op: u8, nan: bool) -> bool { if a.is_nan() || b.is_nan() { nan } else { match op { 0 => a < b, 1 => a > b, 2 => a <= b, 3 => a >= b, 4 => a == b, _ => a != b } } }
#[inline] pub fn c_f2i(x: f64) -> i32 { if x.is_nan() || x >= 9.223372036854775807e18 || x < -9.223372036854775808e18 { 0 } else { (x.trunc() as i64) as i32 } }
/// x87 frndint with the default control word (round to nearest, ties to even).
#[inline] pub fn c_round(x: f64) -> f64 { x.round_ties_even() }
/// fistp dword / word of a rounded value: NaN or outside the target range gives the integer indefinite (0x80000000 / 0x8000).
#[inline] pub fn c_fist32(x: f64) -> i32 { let r = x.round_ties_even(); if r.is_nan() || r >= 2147483648.0 || r < -2147483648.0 { i32::MIN } else { r as i32 } }
#[inline] pub fn c_fist16(x: f64) -> i16 { let r = x.round_ties_even(); if r.is_nan() || r >= 32768.0 || r < -32768.0 { i16::MIN } else { r as i16 } }
#[inline] pub fn c_div_i64(a: i64, b: i64) -> i64 { if b == 0 { 0 } else { a.wrapping_div(b) } }
#[inline] pub fn c_rem_i64(a: i64, b: i64) -> i64 { if b == 0 { 0 } else { a.wrapping_rem(b) } }
'''

def ghidra_name(n, kind):
    """the decompile's label of a bare address in the call maps and --global options (they hold addresses only): an
    8-digit address A (optionally thunk_A) -> kind + A (thunk_ + kind + A); 0xA / _0xA / 0xA_n -> kind + A, '_' + kind +
    A, kind + A + '_n' (Ghidra's naming); anything else (C library and API names) unchanged"""
    m = re.fullmatch(r'(_?)(thunk_)?(?:0x)?([0-9a-f]{8})(_\d+)?', n)
    if not m: return n
    return m.group(1) + (m.group(2) or '') + kind + m.group(3) + (m.group(4) or '')


def main():
    a = sys.argv[1:]
    if not a or a[0] == '--prelude': print(PRELUDE); return
    opts = {'globals': {}, 'calls': {}, 'scratch': 'SCRATCH', 'src': genio.path_label(a[0])}   # the file name on every OS (Windows paths use \)
    i = 1
    while i < len(a):
        o = a[i]; v = a[i + 1] if i + 1 < len(a) else None
        if o == '--name': opts['name'] = v
        elif o == '--global': n, t = v.split('=', 1); opts['globals'][ghidra_name(n, 'DAT_')] = parse_ctype(t)
        elif o == '--f32vars': opts['f32vars'] = set(v.split(','))
        elif o == '--narrow-report': opts['narrow_report'] = v   # TSV of every narrowing-cast site: ordinal line rank fired
        elif o == '--narrow-casts':   # see the cast branch; the allowed ordinals come from the site check (narrowcheck.py)
            if v == 'all' and '--narrow-casts-all-unchecked' not in a:
                # (DM 2026-12-06) 'all' also rounds casts that never round in the original: another port's site check found
                # 15 `(float)<double constant>` compares (FCOMP qword) among 54 sites. Only the allow-list mode is supported
                raise SystemExit('--narrow-casts all is unchecked (it rounds compares that never round): give the site check\'s '
                                 'ordinals, or add --narrow-casts-all-unchecked 1 for an experiment')
            opts['narrow'] = 'all' if v == 'all' else {int(x) for x in v.split(',') if x}
        elif o == '--narrow-casts-all-unchecked': pass   # the experiment override, read above
        elif o == '--glslots': opts['glslots'] = v
        elif o == '--glprotos': opts['glprotos'] = v
        elif o == '--localtypes':   # name=type,... : declared types of locals overridden per function (0x40d910: undefined8 = double)
            opts['localtypes'] = dict(x.split('=', 1) for x in v.split(','))
        elif o == '--calls': opts['calls'].update({ghidra_name(k, 'FUN_'): e for k, e in ast.literal_eval(open(v).read()).items()})
        elif o == '--scratch': opts['scratch'] = v
        elif o == '--signature': opts['signature'] = v.split(',')
        elif o == '--asm-types': opts['asm'] = v
        elif o == '--width-base': opts['width_base'] = v   # the dec2 text a line-preserving refpatched input was made from (narrow carry, 0043a880 only)
        elif o == '--width-base-row': opts['width_base_row'] = v   # its refpatches/MANIFEST.tsv row, recorded in the output
        elif o == '--width-facts': opts['width_facts'] = v   # site facts v6 file: per-site access widths of mixed-width globals (needs --asm-types); default off
        elif o == '--nan': opts['nan'] = v           # the decompile with the NaN terms kept (NanDecomp.java / RenderDecomp.java)
        elif o == '--nanbase': opts['nanbase'] = v   # the unpatched decompile the input was made from (reference patches)
        elif o == '--nanclass': opts['nanclass'] = v   # N=C,...: class of operator N that the decompile does not give (patch-added)
        elif o == '--ghidra-types': opts['gtypes'] = v   # decomp/globaltypes.tsv (GlobalTypes.java): the decompiler's type per global per function
        elif o == '--trace': opts['trace'] = v == '1'
        elif o == '--x87-ext':   # 1: float10 values as a2m_x87::X80 (see the --x87-ext block above Gen); default off
            if v == '1': opts['x87ext'] = True; BASE['float10'] = F80
        elif o == '--x87-casts': opts['x87c'] = {int(x) for x in v.split(',') if x}   # allowed (double)-of-float10 ordinals
        elif o == '--x87-cast-report': opts['x87c_report'] = v   # TSV of every (double)-of-float10 site (as --narrow-report)
        elif o == '--gen':   # comma-separated addresses of functions that are generated too: call entries from their signatures
            for addr in v.split(','):
                opts['calls']['FUN_' + addr] = gen_call_entry(addr, opts.get('decdir', DEC2))
        else: raise SystemExit('unknown option ' + o)
        i += 2
    if opts.get('glslots') and opts.get('glprotos'):   # slot address -> parameter types of its GL prototype
        pr = {}
        for l in open(opts['glprotos']):
            w = l.split()
            if w and not w[0].startswith('#'): pr[w[0]] = w[2:]
        opts['glproto'] = {}
        for l in open(opts['glslots']).read().split('\n')[1:]:
            if l and l.split('\t')[1] in pr: opts['glproto'][int(l.split('\t')[0], 16)] = pr[l.split('\t')[1]]
    if opts.get('asm'):
        fa = int(re.search(r'([0-9a-f]{8})\.c$', a[0]).group(1), 16)
        fa = {0x405951: 0x405950, 0x4491c1: 0x4491c0}.get(fa, fa)   # pseudo-address of WinMain's boot part (make_00405951.py): WinMain's code
        opts['explicit'] = set(opts['globals'])   # types given with --global, before the asm types are merged
        t, notes = asm_global_types(opts['asm'], fa, opts.get('decdir', DEC2))
        for n, ty in t.items(): opts['globals'].setdefault(n, ty)
        # mixed-width globals (class fix 2026-11-18, 0x44c270 / 0x4b3462): the widths the C text gives by explicit casts
        # (`*(undefinedN *)(&DAT_x ...)`) account for those accesses; if exactly one asm width is left, it is the width
        # of the uncast uses (`DAT_x`, `(&DAT_x)[i]`), which therefore get that unsigned type instead of the default
        csrc = open(a[0]).read()
        for ma, msz in re.findall(r'0x([0-9a-f]+) accessed with sizes \[([0-9, ]+)\]', '; '.join(notes)):
            name = 'DAT_%08x' % int(ma, 16)
            if name in opts['explicit']: continue
            sizes = {int(x) for x in msz.split(',')}
            castw = {int(w) for w in re.findall(r'\*\(\w*?(\d)\s*\*\)\s*\(?&_?%s\b' % name, csrc)}
            castw |= {4 for _ in re.findall(r'\*\((?:int|uint)\s*\*\)\s*\(?&_?%s\b' % name, csrc)}
            castw |= {2 for _ in re.findall(r'\*\((?:short|ushort)\s*\*\)\s*\(?&_?%s\b' % name, csrc)}
            castw |= {1 for _ in re.findall(r'\*\((?:char|byte)\s*\*\)\s*\(?&_?%s\b' % name, csrc)}
            left = sizes - castw
            if castw and len(left) == 1 and re.search(r'(?<![\w*)])\(?&?_?%s\b(?!\s*\+)' % name, csrc):
                w = left.pop(); ty = {1: U8, 2: U16, 4: U32}.get(w)
                if ty: opts['globals'][name] = ty; opts['globals']['_' + name] = ty; notes.append('%s: uncast uses %d-byte (casts cover %s)' % (name, w, sorted(castw)))
        opts['fconsts'] = asm_float_consts(opts['asm'], fa, opts.get('decdir', DEC2))
        opts['fi_disps'], opts['fst_disps'] = asm_fi_disps(opts['asm'], fa, opts.get('decdir', DEC2))
        opts['fild_qword'] = _FILD_QWORD
        opts['fl_disps'] = _FL_DISPS
        opts['param_signs'] = asm_param_signs(opts['asm'], fa, opts.get('decdir', DEC2))
        opts['sign_unknown'] = {('DAT_%08x' % int(m, 16)) for m in re.findall(r'0x([0-9a-f]+) \d-byte, sign not seen', '; '.join(notes))}
        if opts.get('gtypes'):
            # signedness from the decompiler's own type of each global in this function (class fix 2026-11-23, 0x40fc00:
            # the shift of 0x4efb50 by 0x10 is a uint shift; the default int made it arithmetic): an integer type whose width
            # agrees with what is known replaces the inferred / default type; --global stays first
            opts['gsize'] = {}; opts['gtyped'] = set()
            for row in open(opts['gtypes']):
                f = row.rstrip('\n').split('\t')
                if len(f) < 5 or f[0] != '%08x' % fa: continue
                opts['gtyped'].add(f[1]); opts['gtyped'].add('_' + f[1])
                # the decompiler's element size of each global (2026-11-24): `&DAT_x + n` scales n by it in C
                msz = re.fullmatch(r'undefined([248])|(int|uint|float|dword)|(short|ushort|word)|(double|longlong|ulonglong|undefined8)', f[3])
                if msz: opts['gsize'][f[1]] = int(msz.group(1)) if msz.group(1) else 4 if msz.group(2) else 2 if msz.group(3) else 8
                isptr = f[3].endswith('*')
                # class fix (2026-11-24, 0x40fa90: the camera matrix 0x6ac220.. was read as int and converted): a float /
                # double global the asm and --global leave untyped takes the decompiler's float type
                if f[3] in ('float', 'double') and f[1] not in opts['explicit'] and f[1] not in opts['globals']:
                    ft = T('float', 4 if f[3] == 'float' else 8)
                    opts['globals'][f[1]] = ft; opts['globals'].setdefault('_' + f[1], ft); notes.append('%s: decompiler type %s' % (f[1], f[3]))
                    continue
                # class fix (2026-11-24, 0x41edb0, the voice volume bytes at 0x4b326d indexed by slot * 0x14): a global the asm
                # does not name directly (reached through a base register) and the decompiler types undefined / undefined1 /
                # undefined2 is that many bytes wide; the I32 default scaled its index by 4 (every effect at minimum volume)
                # (only for globals the C text uses solely in that index form: a scalar `DAT_x = CONCAT31(..)` is wider)
                if f[3] in ('undefined', 'undefined1', 'undefined2') and f[1] not in opts['explicit'] and f[1] not in opts['globals'] \
                   and re.search(r'\(&%s\)\[' % re.escape(f[1]), csrc) and not re.search(r'(?<![&\w])%s\b(?!\)\[)' % re.escape(f[1]), csrc):
                    ut = U16 if f[3] == 'undefined2' else U8
                    opts['globals'][f[1]] = ut; notes.append('%s: decompiler type %s (index form)' % (f[1], f[3]))   # not _DAT_x: Ghidra's other-width name
                    continue
                if f[3] not in ('int', 'uint', 'short', 'ushort', 'char', 'byte') and not isptr: continue
                name = f[1]
                if name in opts['explicit']: continue
                try: ct = parse_ctype(f[3])
                except SyntaxError: continue
                cur = opts['globals'].get(name)
                # pointer types (2026-11-23, module 4: 0x623688 float *) only where nothing better is known: a 4-byte global
                if (isptr and (cur is None or (cur.kind == 'int' and cur.size == 4))) or \
                   (not isptr and (cur is None or (cur.kind == 'int' and cur.size == ct.size))):
                    if cur is None or cur.signed != ct.signed: notes.append('%s: decompiler type %s' % (name, f[3]))
                    opts['globals'][name] = ct; opts['globals'].setdefault('_' + name, ct)
                    opts['sign_unknown'].discard(name)
        if notes: print('// c2rs asm-types notes: ' + '; '.join(notes))
    opts['fid'] = re.search(r'([0-9a-f]{8})\.c$', a[0]).group(1) if re.search(r'([0-9a-f]{8})\.c$', a[0]) else '0'
    mnotes = []
    raw = open(a[0]).read()
    if opts.get('width_facts'): load_width_facts(opts, a[0])
    csrc = merge_split_locals(raw, mnotes)   # first: locals a callee fills through an array are not stale
    if opts.get('asm') and opts.get('fid', '0') != '0':   # stack-local CONCAT11 widenings take the original's sign (2026-12-05)
        names = frozenset(int(x, 16) for x in re.findall(r'\b(?:local|[a-z]{1,3}Stack)_([0-9a-f]+)\b', csrc))
        csrc = signed_concats(csrc, asm_local_signs(opts['asm'], int(opts['fid'], 16), opts.get('decdir', DEC2), names), mnotes)
    st = stale_stores(csrc)
    opts['stale_lines'] = {ln for ln, _, _ in st}
    for ln, lo, hi in st: print('// c2rs stale store: line %d bytes %d..%d' % (ln, lo, hi))
    if mnotes: print('// c2rs locals notes: ' + '; '.join(mnotes))
    if opts.get('width_facts'):
        if csrc.count('\n') != raw.count('\n'): raise SiteReject('format', 'a text rewrite before parsing changed the line count: rows keyed by line cannot be matched')
        if not opts.get('asm'): raise SyntaxError('--width-facts needs --asm-types')
        width_audit(opts, csrc)
    out = translate(csrc, opts)
    if opts.get('width_carry_lines'):
        # the differing lines' emitted text is byte-identical with and without the width sites (traced runs: the statement
        # segment holding the line; key 0 = the text before the first statement, the declarations)
        def segs(o):
            o = copy.deepcopy(o); o['trace'] = True; d, key = {0: []}, 0
            for l in translate(csrc, o).split('\n'):
                m = re.search(r'crate::gen::tr\(0x%s, (\d+)\);' % re.escape(o['fid']), l)
                if m: key = int(m.group(1)); d.setdefault(key, []); continue
                d[key].append(l)
            return d
        on = segs(opts); off = segs(dict(opts, width_site={}))
        for ln in opts['width_carry_lines']:
            k = max(x for x in on if x <= ln)
            if on.get(k) != off.get(k): raise SiteReject('carry', 'the differing line %d: its emitted text (statement at line %d) differs from the flag-off text' % (ln, k))
        print('// c2rs width carry: %d differing lines emitted as flag-off (byte-identical): %s' % (len(opts['width_carry_lines']), ','.join(map(str, opts['width_carry_lines']))))
    print(out)
    for seq, rep in (('narrow', opts.get('narrow_report')), ('x87c', opts.get('x87c_report'))):
        if not rep: continue
        # one row per explicit narrowing cast (float of a double / float10), for the site check (narrowcheck.py): the
        # ordinal --narrow-casts takes, the line in the input text and the site's rank among such casts on that line
        # (x87c: the (double) casts of a float10, --x87-casts); with --x87-ext a 5th column f80 marks float10 operands
        rows = sorted(opts.get(seq + '_rows', []), key=lambda r: (r[1], r[2]))
        rank, out = {}, []
        f80 = opts.get(seq + '_f80', set()) if opts.get('x87ext') else None
        for k, ln, ti, fired in rows:
            rank[ln] = rank.get(ln, -1) + 1
            out.append('%d\t%d\t%d\t%d' % (k, ln, rank[ln], fired) + ('' if f80 is None else '\t%d' % (k in f80)))
        open(rep, 'w', newline='\n', encoding='utf-8').write('ordinal\tline\trank\tfired' + ('' if f80 is None else '\tf80') + '\n' + ''.join(l + '\n' for l in sorted(out, key=lambda l: int(l.split()[0]))))

if __name__ == '__main__':
    main()
