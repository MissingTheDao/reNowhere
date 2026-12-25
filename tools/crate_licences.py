#!/usr/bin/env python3
"""crate_licences.py [--check]: writes LICENSES-RUST.txt, the licence texts of everything from others that is linked into the
launcher (the only program in the packages) on Linux and on Windows: the Rust libraries (cargo's own list for each target, texts
from the local cargo registry), the parts of Rust's standard library (texts from the toolchain's own notice), the MinGW-w64
runtime on Windows, and the Apache License 2.0 once. Offline. --check: fails when the file is not what would be written now.
Fails on a library without a licence text and on a licence outside PERMISSIVE."""
import glob, html, os, re, subprocess, sys

PORT4 = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(PORT4, 'LICENSES-RUST.txt')
TARGETS = [('Linux', 'x86_64-unknown-linux-gnu', []), ('Windows', 'x86_64-pc-windows-gnu', ['--features', 'sdl3-sys/build-from-source-static'])]
PACKAGE = 'launcher'
# in the order of preference where a library offers a choice
PERMISSIVE = ['MIT', 'Zlib', '0BSD', 'ISC', 'BSD-2-Clause', 'BSD-3-Clause', 'Apache-2.0']
# rlibs of the standard library that are Rust's own source, or not linked into a program (tests, macros)
STD_OWN = {'alloc', 'core', 'std', 'std_detect', 'sysroot', 'unwind', 'panic_unwind', 'panic_abort', 'compiler_builtins', 'proc_macro',
           'profiler_builtins', 'test', 'getopts', 'rustc_literal_escaper'}
# in the standard library, but missing from the toolchain's own notice (parts of its backtrace); all four offer the Apache License 2.0
STD_UNLISTED = {'addr2line', 'adler2', 'miniz_oxide', 'object'}
MINGW = '/usr/share/licenses/mingw-w64-crt/COPYING.MinGW-w64-runtime.txt'


class Fail(Exception):
    pass


def run(*cmd):
    r = subprocess.run(cmd, cwd=PORT4, capture_output=True, text=True)
    if r.returncode:
        raise Fail('%s: %s' % (' '.join(cmd[:2]), r.stderr.strip()[-300:]))
    return r.stdout


def choose(expr, name):
    """the licence used of an SPDX expression: one of a plain choice; every part of an AND must be permissive"""
    opts = [o.strip(' ()') for o in re.split(r'\bOR\b|/', expr or '')]
    for p in PERMISSIVE:
        if p in opts:
            return p
    raise Fail('%s: licence "%s" is not one of the permissive ones: decide by hand' % (name, expr))


def text_of(folder, lic, name):
    """the licence file of a library for the chosen licence: LICENSE-<lic>*, else its only general licence file"""
    files = [f for f in sorted(os.listdir(folder)) if os.path.isfile(os.path.join(folder, f)) and re.match(r'(?i)(un)?licen[sc]e|copying', f)]
    own = [f for f in files if re.search(r'(?i)[-_.]%s([-_.]|$)' % re.escape(lic.split('-')[0]), f)]
    plain = [f for f in files if re.fullmatch(r'(?i)(licen[sc]e|copying)(\.(md|txt))?', f)]
    pick = own or plain
    if not pick:
        raise Fail('%s: no licence text for %s in %s' % (name, lic, folder))
    with open(os.path.join(folder, pick[0]), encoding='utf-8') as f:
        t = f.read().replace('\r\n', '\n').strip()
    if len(t) < 200:
        raise Fail('%s: %s holds no licence text' % (name, pick[0]))
    return t


def inner_texts(folder):
    """{file: text} of a library's licenses/ folder: code of others inside it"""
    d = {}
    for base, dirs, files in os.walk(os.path.join(folder, 'licenses')):
        dirs.sort()
        for n in sorted(files):
            p = os.path.join(base, n)
            with open(p, encoding='utf-8') as f:
                d[os.path.relpath(p, os.path.join(folder, 'licenses'))] = f.read().replace('\r\n', '\n').strip()
    return d


def libraries(target, extra):
    """{(name, version): licence expression} of the external libraries linked into the launcher"""
    out = run('cargo', 'tree', '-p', PACKAGE, '-e', 'normal,no-proc-macro', '--target', target, *extra, '--locked', '--offline', '--prefix', 'none', '-f', '{p}|{l}')
    libs = {}
    for l in out.splitlines():
        m = re.match(r'(\S+) v(\S+)(?: \((/[^)]*)\))?\s*\|(.*?)(?: \(\*\))?$', l.replace(' (*)|', '|'))
        if not m:
            raise Fail('cargo tree: line not understood: ' + l[:120])
        if not m[3]:   # a path = one of our own
            libs[m[1], m[2]] = m[4].strip()
    if not libs:
        raise Fail('cargo tree listed no library for ' + target)
    return libs


def folders():
    import json
    meta = json.loads(run('cargo', 'metadata', '--locked', '--offline', '--format-version', '1'))
    return {(p['name'], p['version']): os.path.dirname(p['manifest_path']) for p in meta['packages']}


def std_notices(sysroot):
    """{name with _: [(name-version, licence, {file: text})]} from the toolchain's notice of the standard library"""
    f = os.path.join(sysroot, 'share/doc/rust/COPYRIGHT-library.html')
    if not os.path.isfile(f):
        raise Fail('no %s (rustup component rust-docs)' % f)
    with open(f, encoding='utf-8') as h:
        parts = re.split(r'<h3>\U0001F4E6 ', h.read())[1:]
    d = {}
    for p in parts:
        nv = p[:p.index('</h3>')]
        name = re.match(r'(.+?)-\d', nv)[1].replace('-', '_')
        lic = re.search(r'<b>License:</b> ([^<]*)', p)
        files = {html.unescape(a): html.unescape(b).replace('\r\n', '\n').strip('\n')
                 for a, b in re.findall(r'<summary><code>([^<]*)</code></summary>\s*<pre>(.*?)</pre>', p, re.S)}
        d.setdefault(name, []).append((nv, html.unescape(lic[1]).strip() if lic else '', files))
    return d


def std_parts(sysroot, target):
    libdir = os.path.join(sysroot, 'lib/rustlib', target, 'lib')
    names = {re.sub(r'-[0-9a-f]+\.rlib$', '', os.path.basename(p))[3:] for p in glob.glob(os.path.join(libdir, '*.rlib'))}
    if 'std' not in names:
        raise Fail('no standard library for ' + target)
    return sorted(n for n in names - STD_OWN if not n.startswith('rustc_std_workspace'))


def build():
    sysroot = run('rustc', '--print', 'sysroot').strip()
    rustc = run('rustc', '--version').split()[1]
    where, texts = folders(), {}   # text -> {title: set of systems}

    def add(title, text, system):
        texts.setdefault(text, {}).setdefault(title, set()).add(system)

    notices, unlisted, inner = std_notices(sysroot), {}, set()
    for system, target, extra in TARGETS:
        for (n, v), lic in libraries(target, extra).items():
            c = choose(lic, n)
            add('%s %s (%s)' % (n, v, c), text_of(where[n, v], c, n), system)
            for f, t in inner_texts(where[n, v]).items():
                if 'Apache License' in t[:200]:   # its text is below
                    inner.add('%s, inside %s %s' % (f, n, v))
                else:
                    add('%s %s, code of others inside it (licenses/%s)' % (n, v, f), t, system)
        for n in std_parts(sysroot, target):
            if n in STD_UNLISTED and n not in notices:
                unlisted.setdefault(n, set()).add(system)
                continue
            if n not in notices:
                raise Fail('standard library part %s: not in the toolchain\'s notice' % n)
            for nv, lic, files in notices[n]:   # more than one version may be listed: all of them
                c = choose(lic, nv)
                hit = [t for f, t in sorted(files.items()) if re.search(r'(?i)[-_.]%s' % re.escape(c.split('-')[0]), f)] \
                    or [t for f, t in sorted(files.items()) if re.fullmatch(r'(?i)(licen[sc]e|copying)(\.(md|txt))?', f)]
                if not hit:
                    raise Fail('standard library part %s: no text for %s' % (nv, c))
                add("%s (%s; in Rust's standard library)" % (nv, c), hit[0].strip(), system)
    for f, title in [(MINGW, 'MinGW-w64 runtime')]:
        if not os.path.isfile(f):
            raise Fail('no ' + f)
        with open(f, encoding='utf-8') as h:
            add(title, h.read().replace('\r\n', '\n').strip(), 'Windows')
    with open(os.path.join(sysroot, 'share/doc/rust/licenses/Apache-2.0.txt'), encoding='utf-8') as h:
        apache = h.read().strip()
    used = ["Rust's standard library %s (The Rust Project contributors)" % rustc] + ['%s, a part of it' % n for n in sorted(unlisted)] + sorted(inner) + ["LLVM's libunwind (Linux; with LLVM Exceptions)"]
    systems = lambda s: '' if len(s) == len(TARGETS) else ', %s only' % ' and '.join(sorted(s))
    line = '-' * 100
    out = ['Licences of the libraries inside the reNowhere launcher', '=======================================================', '',
           'Written by tools/crate_licences.py. The texts of SDL3 and Zig: LICENSES-SDL3-ZIG.txt. Where a library offers a choice of',
           'licences, the one named here is used. Equal texts are shown once.', '']
    for text, titles in sorted(texts.items(), key=lambda kv: (min(kv[1]).lower(), kv[0])):
        out += [line] + ['%s%s' % (t, systems(s)) for t, s in sorted(titles.items(), key=lambda k: k[0].lower())] + [line, '', text, '']
    out += [line, 'Apache License 2.0, used by:'] + ['  ' + u for u in used] + [line, '', apache, '']
    return '\n'.join(out)


def main():
    try:
        new = build()
        if '--check' in sys.argv[1:]:
            old = open(OUT, encoding='utf-8').read() if os.path.isfile(OUT) else ''
            if old != new:
                raise Fail('LICENSES-RUST.txt is not up to date: run tools/crate_licences.py')
        else:
            with open(OUT, 'w', encoding='utf-8', newline='\n') as f:
                f.write(new)
    except Fail as e:
        print('crate licences: FAILED: %s' % e, file=sys.stderr)
        return 1
    print('crate licences: %s, %d bytes' % ('up to date' if '--check' in sys.argv[1:] else 'written', len(new.encode())))
    return 0


if __name__ == '__main__':
    sys.exit(main())
