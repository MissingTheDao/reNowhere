#!/usr/bin/env python3
"""export_public.py: copies the publishable part of the repository (port4's PUBLIC allow-list minus the generated
code) into an empty folder and lint-scans it (option C, step 8). The
public set is the PUBLIC allow-list below.
Usage: export_public.py <outdir> [--list] [--allow-dirty]   (--list: print what would be exported, copy nothing)
Lint rules: label (Ghidra address labels), locals, syntax (decompiler syntax outside the translator), internal,
names (other projects and private paths, private list), binary (only allowed asset types). No opt-out comments.
Exit 1 if the scan finds anything. Draft by the local model from a spec; rewritten in review (paths, counts, the scan)."""
import collections, fnmatch, os, re, shutil, subprocess, sys

PORT4 = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.dirname(PORT4)
EXTRA_GENERATED = ['render/src/byaddr.rs', 'render/src/byaddr.tsv', 'sim/examples/common/byaddr.rs',
                   'sim/examples/common/byaddr.tsv', 'render/examples/rbyaddr.rs', 'render/examples/rbyaddr.tsv']
# synthetic translator tests (Ghidra-style local names are their content) and the translator's per-function options
ALLOW_LOCALS = ['tools/c2rs_tests/*', 'sim/src/gen/selftest.rs', 'tools/gen_game.py']   # gen_game: per-function variable hints
# the translator reads Ghidra's C: its generic syntax words (piece functions, untyped-byte types) may appear there
ALLOW_SYNTAX = ['tools/c2rs.py', 'tools/c2rs_split.py', 'tools/c2rs_script.py', 'tools/c2rs_calls/*', 'tools/gen_game.py',
                'tools/refpatches/*', 'tools/c2rs_tests/*', 'sim/src/gen/selftest.rs']
# binary files that may be exported (everything else that is not UTF-8 text stops the export)
BINARY_OK = ['launcher/assets/*.png', 'render/assets/*.rgba', 'render/assets/*.png', 'render/assets/*.ttf', 'render/assets/*.otf', 'render/assets/*.ico']
# the public tree: an explicit allow-list (fnmatch; '*' also matches '/'), minus the generated files
PUBLIC = ['Cargo.toml', 'Cargo.lock', 'LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE', 'audio/*', 'formats/Cargo.toml', 'formats/src/*', 'sim/Cargo.toml', 'sim/src/*',
          'render/Cargo.toml', 'render/src/*', 'render/assets/*', 'render/examples/rplay.rs', 'launcher/*', 'upscale/*',
          'texdump/*', 'tools/c2rs.py', 'tools/c2rs_calls/*', 'tools/c2rs_split.py', 'tools/c2rs_script.py',
          'tools/fnindex.py', 'tools/objdump_compat.py', 'tools/refpatch.py', 'tools/refpatch_mkall.py', 'tools/refpatches/*', 'tools/gen_game.py',
          'tools/decompile_game.py', 'tools/build_game.py', 'tools/own_tools.py', 'tools/test_own_tools.py', 'tools/test_build_files.py', 'tools/build_tools.json', 'tools/make_appimage.sh', 'tools/release_linux.sh', 'tools/export_public.py', 'tools/ghidra/*', 'tools/c2rs_in/glslots.tsv',
          'tools/c2rs_tests/*', 'tools/edition.py', 'tools/edition_map.py', 'tools/editions/*']
RULES = {
    # Ghidra's labels of the game's code and data (FUN_/DAT_/PTR_/LAB_ + address): the public tree uses bare addresses
    'label': re.compile(r'\b_?(?:thunk_)?(?:FUN|DAT|PTR|LAB|EXT|SUB|switchD|caseD)_(?:\w+_)?[0-9a-fA-F]{6,8}\b'),
    # Ghidra's local names mark a quoted decompile statement
    'locals': re.compile(r'\b(?:[a-z]{1,3}Var\d+|local_[0-9a-f]+|param_\d+|extraout_\w+|in_(?:[A-Z]{2,}|stack_)\w*|'
                         r'unaff_\w+|[a-z]{1,3}Stack_[0-9a-f]+)\b'),
    # decompiler syntax outside the translator: casts through code pointers, piece functions, untyped-byte types
    'syntax': re.compile(r'\(code \*\)|\bCONCAT\d\d\b|\bSUB\d\d\(|\bundefined[1-8]?\b|\._\d+_\d+_'),
    'internal': re.compile(r'LOCAL\sONLY'),
}
# other projects' names and private paths: kept out of the public tree, so the list itself is private
# (tools/private/ is never exported)
NAMES_FILE = os.path.join(PORT4, 'tools', 'private', 'lint_names.txt')


def names_rule():
    if not os.path.isfile(NAMES_FILE):
        sys.exit('missing %s (the private name list); nothing exported' % NAMES_FILE)
    words = [w.strip() for w in open(NAMES_FILE, encoding='utf-8') if w.strip() and not w.startswith('#')]
    def one(w):
        rx = re.escape(w).replace(r'\ ', r'[\s_-]*')
        return (r'\b' if w[0].isalnum() else '') + rx + (r'\b' if w[-1].isalnum() else '')
    return re.compile('|'.join(one(w) for w in words), re.I)


def tracked():
    out = subprocess.run(['git', 'ls-files', '-z', 'port4'], cwd=ROOT, capture_output=True, check=True).stdout
    return [p[len('port4/'):] for p in out.decode().split('\0') if p]


def generated():
    g = set(EXTRA_GENERATED)
    for line in open(os.path.join(PORT4, 'tools/ghidra/gen.sha256')):
        if line.strip():
            g.add(line.split(None, 1)[1].strip())
    return g


def reason(rel, gen):
    if rel in gen:
        return 'generated'
    if not any(fnmatch.fnmatch(rel, p) for p in PUBLIC):
        return 'not public'
    return None


# the edition files hold addresses and primitive types only (tools/edition.py): every line of them must match this grammar
EDITION_GRAMMAR = {
    'tools/editions/*.pins.tsv': re.compile(r'(#.*|data [0-9a-f]{8} [124-]|func [+-][0-9a-f]{8})?'),
    'tools/editions/*.tsv': re.compile(r'(#.*|blk\t[0-9a-f]{8}\t[0-9a-f]{8}\t[0-9a-f]+|ptr\t[0-9a-f]{8}\t[0-9a-f]{8}|'
                                       r'iat\t[0-9a-f]{8}\t[0-9a-f]{8}\t[A-Z0-9_.]+![A-Za-z0-9_#]+)?'),
    'tools/editions/*.sha256': re.compile(r'([0-9a-f]{64}  [\w./-]+)?'),
    'tools/ghidra/pins.txt': re.compile(r'(#.*|data [0-9a-f]{8} [124-]|func [+-][0-9a-f]{8})?'),
    'tools/ghidra/decomp.sha256': re.compile(r'([0-9a-f]{64}  (?:dec[235]n?/(?:[0-9a-f]{8}\.c)?|globaltypes\.tsv|scripts/gl_protos\.txt))?'),
}


def lint(outdir, files):
    found, names = collections.defaultdict(list), names_rule()
    for rel in files:
        gram = next((rx for p, rx in EDITION_GRAMMAR.items() if fnmatch.fnmatch(rel, p)), None)
        if gram is not None:
            for n, line in enumerate(open(os.path.join(outdir, 'port4', rel), encoding='utf-8').read().split('\n'), 1):
                if not gram.fullmatch(line) or any(rx.search(line) for rx in list(RULES.values()) + [names]):
                    found['edition'].append((rel, n, line.strip()[:120]))
            continue
        if rel.startswith('tools/editions/'):
            found['edition'].append((rel, 0, 'not an edition map, pin or manifest file'))
            continue
        raw = open(os.path.join(outdir, 'port4', rel), 'rb').read()
        try:
            text = raw.decode('utf-8')
        except UnicodeDecodeError:
            if not any(fnmatch.fnmatch(rel, p) for p in BINARY_OK):
                found['binary'].append((rel, 0, 'not UTF-8 text and not an allowed asset type'))
            continue
        for n, line in enumerate(text.split('\n'), 1):
            for name, rx in list(RULES.items()) + [('names', names)]:
                if name == 'locals' and any(fnmatch.fnmatch(rel, p) for p in ALLOW_LOCALS):
                    continue
                if name == 'syntax' and any(fnmatch.fnmatch(rel, p) for p in ALLOW_SYNTAX):
                    continue
                if rx.search(line):
                    found[name].append((rel, n, line.strip()[:120]))
    return found


def committed(keep):
    """the export is the committed tree: a modified file in the export set stops it (a release = a commit)"""
    out = subprocess.run(['git', 'status', '--porcelain', '--', '.'], cwd=PORT4, capture_output=True, text=True, check=True).stdout
    paths = [l[3:].strip('"') for l in out.splitlines() if l[:2] != '??']
    return [p for p in paths if p.removeprefix('port4/') in keep]


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    outdir, list_only = sys.argv[1], '--list' in sys.argv[2:]
    gen, keep, why = generated(), [], collections.Counter()
    for rel in tracked():
        r = reason(rel, gen)
        if r:
            why[r] += 1
        else:
            keep.append(rel)
    if list_only:
        print('\n'.join(keep))
        return
    d = committed(set(keep))
    if d and '--allow-dirty' not in sys.argv[2:]:
        sys.exit('uncommitted changes in exported files (commit first): ' + ', '.join(d[:10]))
    if os.path.exists(outdir) and os.listdir(outdir):
        sys.exit('%s exists and is not empty' % outdir)
    for rel in keep:
        dst = os.path.join(outdir, 'port4', rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(os.path.join(PORT4, rel), dst)
    # tree manifest: tools/build_game.py checks it before a build (a damaged or edited tree stops early)
    import hashlib
    rows = ['%s  %s' % (hashlib.sha256(open(os.path.join(outdir, 'port4', r), 'rb').read()).hexdigest(), r) for r in sorted(keep)]
    open(os.path.join(outdir, 'port4', 'tree.sha256'), 'w', newline='\n').write('\n'.join(rows) + '\n')
    found = lint(outdir, keep)
    print('exported %d files; excluded: %s' % (len(keep), ', '.join('%s %d' % kv for kv in sorted(why.items()))))
    print('lint: ' + (', '.join('%s %d' % (k, len(v)) for k, v in sorted(found.items())) or 'clean'))
    per_file = collections.Counter()
    for name, rows in sorted(found.items()):
        print('\n== %s' % name)
        for rel, n, t in sorted(rows)[:40]:
            print('  %s:%d: %s' % (rel, n, t))
        for rel, _, _ in rows:
            per_file[rel] += 1
    if per_file:
        print('\n== files with the most findings')
        for rel, c in per_file.most_common(30):
            print('  %5d  %s' % (c, rel))
    sys.exit(1 if found else 0)


if __name__ == '__main__':
    main()
