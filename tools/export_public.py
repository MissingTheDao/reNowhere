#!/usr/bin/env python3
"""export_public.py: copies the publishable part of the repository (port4's PUBLIC allow-list minus the generated
code) into an empty folder and lint-scans it (option C, step 8). The
public set is the PUBLIC allow-list below.
Usage: export_public.py <outdir> [--list] [--allow-dirty] [--release-bin <rplay built with sim/release>]   (--list: print what would be exported, copy nothing)
Lint rules: x87-table (the format of tools/editions/x87helpers.*.tsv), gen-io (tool output: newline/encoding on text opens,
path labels through genio), label (Ghidra address labels), locals, syntax (decompiler syntax outside the translator), internal,
names (other projects and private paths, private list), binary (only allowed asset types), env-direct / env-unlisted
(every env switch the shipped code reads is in DIAG behind env_var! or in ENV_SETTINGS), release-bin (no DIAG name
left as an env read in the given release binary); perf-data, perf-translator,
perf-locals on the hand-written replacements (sim/src/perf, render/src/perf). No opt-out comments.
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
PUBLIC = ['Cargo.toml', 'Cargo.lock', 'LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE', 'LICENSES-SDL3-ZIG.txt', 'LICENSES-RUST.txt', 'audio/*', 'formats/Cargo.toml', 'formats/src/*', 'sim/Cargo.toml', 'sim/src/*',
          'render/Cargo.toml', 'render/src/*', 'render/assets/*', 'render/examples/rplay.rs', 'launcher/*', 'upscale/*',
          'texdump/*', 'tools/c2rs.py', 'tools/c2rs_calls/*', 'tools/c2rs_split.py', 'tools/c2rs_script.py',
          'tools/fnindex.py', 'tools/make_button_icons.py', 'tools/objdump_compat.py', 'tools/refpatch.py', 'tools/refpatch_mkall.py', 'tools/refpatches/*', 'tools/gen_game.py',
          'tools/decompile_game.py', 'tools/build_game.py', 'tools/own_tools.py', 'tools/test_own_tools.py', 'tools/test_build_files.py', 'tools/build_tools.json', 'tools/make_appimage.sh', 'tools/release_linux.sh', 'tools/build_sdl.sh', 'tools/check_elf.sh', 'tools/crate_licences.py', 'tools/export_public.py', 'tools/ghidra/*', 'tools/c2rs_in/glslots.tsv',
          'tools/c2rs_tests/*', 'tools/edition.py', 'tools/edition_map.py', 'tools/editions/*',
          'a2m-x87/*', 'retro-menu/*', 'tools/x87gen.py', 'tools/test_x87_tables.py',
          'tools/genio.py', 'tools/test_genio.py']   # genio: output bytes the same on every OS (c2rs imports it)   # a2m-x87: vendored from a2m-engine (a2m-x87/VENDORED); x87gen.py: a2m's CRT x87 helper translator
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
# the hand-written replacements of generated functions (0.4.0, sim/src/perf, render/src/perf; 2026-12-03: they may
# be public under the strict lint): our own readable code only, so on top of RULES: no game data (a numeric table of 16
# or more literals in one line), no translator output (its stack-frame and guard names) and no generic generated-local
# names; the equality cases (game memory) live outside the repository
PERF_FILES = ['sim/src/perf/*', 'render/src/perf/*']
PERF_RULES = {
    'perf-data': re.compile(r'(?:\b(?:0x[0-9a-fA-F]+|\d+)(?:[iu](?:8|16|32|64))?\s*,\s*){15,}'),
    'perf-translator': re.compile(r'\b__[fg]\b|// c2rs|\bc2rs stale\b'),
    'perf-locals': re.compile(r'\b(?:[a-z]{1,3}Var\d+|[pab][a-z]?\d+|ret\d+)\b'),
}
# environment switches (DM 2026-12-06): every literal env name the shipped code reads (libraries, launcher, rplay; not the
# test examples) is either a diagnostic switch in sim/src/lib.rs DIAG, read only through env_var! (a release build drops
# it), or a setting / platform variable listed here. A new switch that is in neither list is a finding, so the next
# opt-in diagnostic cannot slip into the player's build. Reads through a variable name (rplay's num(), upscale's env())
# are not seen by this rule; the --release-bin check below covers the built binary.
ENV_SETTINGS = {
    # platform and paths
    'APPDATA', 'APPDIR', 'APPIMAGE', 'HOME', 'LOCALAPPDATA', 'SteamDeck', 'SystemDrive', 'SystemRoot', 'XDG_CACHE_HOME',
    'XDG_DATA_HOME', 'GAMEDIR', 'SAVES', 'RENOWHERE_GAME', 'RENOWHERE_HOME', 'RENOWHERE_SAVES', 'RENOWHERE_SRC',
    'RENOWHERE_NO_MENU', 'RENOWHERE_TEXDUMP', 'RENOWHERE_TEXCOLOUR', 'RENOWHERE_UPSCALE', 'TEXDUMP', 'TILE_CORE', 'SEAMCHECK',
    # launcher tests (the launcher's own test hooks)
    'LAUNCHER_GALLERY', 'LAUNCHER_LANG', 'LAUNCHER_WINDOW', 'RENOWHERE_TEST_GAME',
    'LAUNCHER_AUTOPRESS', 'LAUNCHER_CANCEL_AFTER', 'LAUNCHER_PICK', 'LAUNCHER_PREFER', 'LAUNCHER_SEQ', 'LAUNCHER_SHOTS',
    'RENOWHERE_TEST_EU', 'RENOWHERE_TEST_EU_EXE', 'RENOWHERE_TEST_EU_GAME', 'RENOWHERE_TEST_HOME', 'RENOWHERE_TEST_ISO', 'RENOWHERE_TEST_PS1',
    'RENOWHERE_TEST_SRC',
    # build time (launcher/build.rs: cargo's own variables and the release scripts' version and windres; 0.4.0 A9)
    'CARGO_CFG_TARGET_OS', 'CARGO_PKG_VERSION', 'OUT_DIR', 'RENOWHERE_VERSION', 'WINDRES',
    # launcher tests (unzip.rs: a real archive against Python's zipfile, ignored by default)
    'RENOWHERE_TEST_ZIP', 'RENOWHERE_TEST_OUT',
    # the perf harness's case folder (tests and captures; captures themselves are gated by FNCAP in DIAG)
    'FNCAP_DIR',
    # settings (renowhere.cfg and the launcher write them; feature toggles and their tuning values)
    'A2C', 'ACTDIST', 'DRAW', 'MENU', 'RUMBLE', 'ANALOG', 'AUDIOLAT', 'AUDIORING', 'BBGPU', 'CAMSWAP', 'DECALS', 'DITHER', 'DUMPDIR', 'ENHANCE',
    'FADEIN', 'FIXSFX', 'FOG', 'FPS', 'FSR', 'FULLSCREEN', 'HAZE', 'HEAPSIZE', 'HFR', 'HFR2', 'HIRES', 'HUDASPECT',
    'HUDEDGES', 'JUMPBUF', 'MSAA', 'MUTE', 'NOSOUND', 'NOVSYNC', 'PADMAP', 'PERSP', 'PLAQUEDEPTH', 'PORTMENU', 'POSTAA',
    'PRESET', 'PS1BLEND', 'PS1LIGHT', 'PS1RES', 'QUADFIX', 'QUADSPLIT', 'RENDERER', 'RES', 'RSTICK', 'SECS', 'SHADOWACT',
    'SKYDOME', 'SPRLIGHT', 'TEXPACK', 'THREADS', 'TITLESTYLE', 'TRANSLAYER', 'VSYNC', 'WATCHDOG', 'WIDE', 'WIN_H', 'WIN_W',
}
ENV_FILES = ['*.rs']
ENV_SKIP = ['*/examples/*', '*/tests/*', 'sim/src/gen/selftest.rs']
ENV_KEEP = ['render/examples/rplay.rs']
ENV_DIRECT = re.compile(r'env::var(?:_os)?\(\s*"([A-Za-z0-9_]+)"')
ENV_MACRO = re.compile(r'env_var!\(\s*"([A-Za-z0-9_]+)"')


def diag_names(root):
    src = open(os.path.join(root, 'sim', 'src', 'lib.rs'), encoding='utf-8').read()
    return set(re.findall(r'"([A-Za-z0-9_]+)"', src[src.index('pub const DIAG'):src.index('pub const fn is_diag')]))


def env_rule(root, rel, text, diag, found):
    if not any(fnmatch.fnmatch(rel, p) for p in ENV_FILES) or rel == 'sim/src/lib.rs':
        return
    if any(fnmatch.fnmatch(rel, p) for p in ENV_SKIP) and rel not in ENV_KEEP:
        return
    for n, line in enumerate(text.split('\n'), 1):
        for m in ENV_DIRECT.finditer(line):
            k = m.group(1)
            if k in diag:
                found['env-direct'].append((rel, n, '%s is a diagnostic switch read past env_var!' % k))
            elif k not in ENV_SETTINGS:
                found['env-unlisted'].append((rel, n, '%s: neither in DIAG nor in ENV_SETTINGS' % k))
        for m in ENV_MACRO.finditer(line):
            k = m.group(1)
            if k not in diag and k not in ENV_SETTINGS:
                found['env-unlisted'].append((rel, n, '%s: neither in DIAG nor in ENV_SETTINGS' % k))


def release_bin(path, diag):
    """the built release binary: a DIAG name that is not a log prefix (followed by a space, ':', ']', '=' or '(') means
    an env read survived the gate (2026-12-06: SLOTWATCH_MARK read through plain std::env). Rust packs its string
    literals without separators, so there is no word boundary to look for; a hit that is the start of a longer DIAG
    name (or a listed setting) counts under that name. ELF: the .rodata section only (objcopy)"""
    data, hits = open(path, 'rb').read(), []
    if data[:4] == b'\x7fELF':   # string literals only: the symbol table names statics after the switches they cache
        import tempfile
        with tempfile.TemporaryDirectory() as td:
            ro = os.path.join(td, 'rodata')
            subprocess.run(['objcopy', '-O', 'binary', '--only-section=.rodata', path, ro], check=True)
            data = open(ro, 'rb').read()
    longer = {k: [l.encode() for l in diag | ENV_SETTINGS if len(l) > len(k) and l.startswith(k)] for k in diag}
    for k in sorted(diag):
        for m in re.finditer(re.escape(k.encode()), data):
            p, e = m.start(), m.end()
            if data[e:e + 1] in (b' ', b':', b']', b'=', b'('):
                continue
            if any(data[p:p + len(l)] == l for l in longer[k]):
                continue
            hits.append((os.path.basename(path), p, '%s in the release binary: %r' % (k, data[max(0, p - 12):e + 12])))
            break
    return hits


# other projects' names and private paths: kept out of the public tree, so the list itself is private
# (tools/private/ is never exported)
NAMES_FILE = os.path.join(PORT4, 'tools', 'private', 'lint_names.txt')


def names_rule():
    if not os.path.isfile(NAMES_FILE):
        sys.exit('missing %s (the private name list); nothing exported' % NAMES_FILE)
    words = [w.strip() for w in open(NAMES_FILE, encoding='utf-8') if w.strip() and not w.startswith('#')]
    def one(w):
        rx = re.escape(w).replace(r'\ ', r'[\s_-]*')
        # not \b: an underscore counts as part of a word there, and a function named after another game got through
        return (r'(?<![A-Za-z0-9])' if w[0].isalnum() else '') + rx + (r'(?![A-Za-z0-9])' if w[-1].isalnum() else '')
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


# whatever lies there is the original's code, translated, whether the lists name it or not (0.5.0: 17 such files were missing in them)
ALWAYS_GENERATED = ['sim/src/gen/fns/*', 'sim/src/gen/mod.rs', 'sim/src/gen/script.rs', 'sim/src/gen/stale.rs', '*/gen_*.rs', '*/x87gen.rs', '*/byaddr.*']
# tests that hold the readable functions against the original's: they carry its code and tables and mean nothing without it. An empty
# file stands in their place, so that the public tree still builds and its other tests run
AGAINST_ORIGINAL = ['sim/src/game/twins*.rs', 'render/src/readable_*twins.rs']
IN_THEIR_PLACE = '//! Tests against the original program; not part of the public tree.\n'


# translated code is known by itself as well, not only by its name: what the tools write at the top of a file, and what a translated function
# looks like. A file that bears such a mark and stands in no list stops the export. The files here say "generated" and hold nothing of the original
BEARS_NO_ORIGINAL = ['render/src/delegate.rs', 'sim/src/perf/proxy.rs', 'sim/src/gen/selftest.rs', 'launcher/src/manifest.rs']
TRANSLATED_HEAD = re.compile(r'^//[!/]? *(?:Generated\b|One module per generated function)', re.M)
TRANSLATED_CODE = re.compile(r'^ *// c2rs (?:asm|notes?|stale)|\bmem\.[ui](?:8|16|32)\(0x[0-9a-f]+u32|^\s*0x[0-9a-f]{8} => Some\(\{ let r = ', re.M)
TRANSLATED_FN = re.compile(r'\bfn [fs]_00[0-9a-f]{6}(?:_\w+)?\s*\(\s*(?:mem|m): &mut Mem, sim: &(?:mut )?Sim')


def bears_original(rel, text):
    """why this Rust file is taken for translated code, whatever its name; None: it is not"""
    if not rel.endswith('.rs') or rel in BEARS_NO_ORIGINAL:
        return None
    if TRANSLATED_HEAD.search(text[:1500]):
        return 'its first lines say that a tool made it'
    m = TRANSLATED_FN.search(text) or TRANSLATED_CODE.search(text)
    return 'translated code: %s' % m.group(0).strip()[:60] if m else None


# the title's logo is traced on the player's computer; its pictures and outlines are never in the repository (render/src/titlelogo.rs has the sizes)
LOGO_BYTES = {1224 * 288 * 4, 1632 * 384 * 4}


def is_owners_logo(rel, size):
    name = rel.lower()
    return not name.endswith(('.rs', '.py')) and (re.search(r'title-?logo|(^|/)logo[-_.]', name) is not None or size in LOGO_BYTES)


def content_check(gen):
    """the marks are good only as long as they are found in every translated file there is"""
    seen = missed = 0
    for rel in tracked():
        if rel.endswith('.rs') and reason(rel, gen) == 'generated' and os.path.getsize(os.path.join(PORT4, rel)):
            seen += 1
            if not bears_original('anywhere.rs', open(os.path.join(PORT4, rel), encoding='utf-8').read()):
                missed += 1
                print('translated, but without a known mark:', rel)
    if missed or seen < 100:
        sys.exit('the check by content knows %d of %d translated files; nothing exported' % (seen - missed, seen))


def left_empty(rel):
    return any(fnmatch.fnmatch(rel, p) for p in AGAINST_ORIGINAL)


def reason(rel, gen):
    if rel in gen or any(fnmatch.fnmatch(rel, p) for p in ALWAYS_GENERATED):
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


# the x87 helper tables (tools/editions/x87helpers.<edition>.tsv; DM 2026-12-07: offsets, lengths, roles, names and sha256
# per entry, never byte content): every row one of these kinds with exactly these columns, names from fixed lists
X87_ENTRIES, X87_ROLES, X87_IMPORTS = ('acos', 'pow'), ('matherr',), ('RaiseException',)
X87_ROWS = re.compile(
    r'entry\t(?:%s)\t[0-9a-f]{8}\tfpu_args=[0-9]\tsha256=[0-9a-f]{64}|role\t[0-9a-f]{8}\t(?:%s)|'
    r'import\t[0-9a-f]{8}\t(?:%s)\t(?:panic|noop)(?:\targs=[0-9]{1,2})?(?:\tret=[0-9]{1,10})?|'
    r'(?:global|const)\t[0-9a-f]{8}\t[1-9][0-9]{0,4}' % ('|'.join(X87_ENTRIES), '|'.join(X87_ROLES), '|'.join(X87_IMPORTS)))
# a comment names things; hex in it may only be an address (8 digits) or, in the first line, the exe hash the table is keyed
# to: no 0x literal, no other run of hex digits with a digit in it (ISO dates aside), no sequence of byte pairs
X87_KEY = re.compile(r'# x87gen helper table \(tools/x87gen\.py\) for bugs\.exe [\w .]+, sha256 [0-9a-f]{64}')
X87_HEXRUN = re.compile(r'(?<![0-9A-Za-z_])[0-9a-fA-F]*[0-9][0-9a-fA-F]*(?![0-9A-Za-z_])')
X87_BYTES = re.compile(r'(?<![0-9A-Za-z_])[0-9a-fA-F]{2}(?:[\s,:-]+[0-9a-fA-F]{2}){2,}(?![0-9A-Za-z_])')


def x87_table_findings(lines):
    """[(line number, text)] of the lines of an x87 helper table outside its format (the first line must be its key)"""
    bad = []
    for n, line in enumerate(lines, 1):
        if n == 1:
            if not X87_KEY.fullmatch(line):
                bad.append((n, line))
            continue
        if not line.startswith('#'):
            if line and not X87_ROWS.fullmatch(line):
                bad.append((n, line))
            continue
        text = re.sub(r'\b\d{4}-\d{2}-\d{2}\b', '', line)
        if ('0x' in text.lower() or X87_BYTES.search(text)
                or any(len(m.group()) not in (1, 8) for m in X87_HEXRUN.finditer(text))):
            bad.append((n, line))
    if not any(l.startswith('entry\t') for l in lines):
        bad.append((0, 'no entry row'))
    return bad


GEN_IO_OPEN = re.compile(r"""open\([^()]*(?:\([^()]*\)[^()]*)*,\s*(['"])[wa]t?\+?\1([^()]*)\)""")
GEN_IO_SPLIT = re.compile(r"""\.r?split\(\s*['"]/['"](?:\s*,\s*1)?\s*\)\s*\[-1\]""")


def text_writes(src):
    """the lines of a script that write a text file without newline= and encoding=, however the call is written: over several lines, with
    mode=, by a path's own open or write_text. Windows puts its own line ends into such a file, and the player's build refuses it"""
    import ast
    bad = []
    for n in ast.walk(ast.parse(src)):
        if not isinstance(n, ast.Call):
            continue
        name = n.func.id if isinstance(n.func, ast.Name) else n.func.attr if isinstance(n.func, ast.Attribute) else ''
        with_ = {k.arg for k in n.keywords}
        given = n.args[:2] + [k.value for k in n.keywords if k.arg == 'mode']
        modes = [a.value for a in given if isinstance(a, ast.Constant) and isinstance(a.value, str) and re.fullmatch(r'[rt+]*[wax][t+]*|r[t]?\+[t]?', a.value)]
        writes = name == 'write_text' or name in ('open', 'fdopen', 'NamedTemporaryFile', 'TemporaryFile') and modes
        if writes and not {'newline', 'encoding'} <= with_:
            bad.append(n.lineno)
    return bad


def gen_io_bad(line):
    """a text-mode output open without newline= and encoding=, or a hand split of a path on '/'"""
    return (any('newline=' not in m.group(2) or 'encoding=' not in m.group(2) for m in GEN_IO_OPEN.finditer(line))
            or bool(GEN_IO_SPLIT.search(line)))


def lint(outdir, files):
    found, names = collections.defaultdict(list), names_rule()
    diag = diag_names(os.path.join(outdir, 'port4'))
    for rel in files:
        if fnmatch.fnmatch(rel, 'tools/editions/x87helpers.*.tsv'):
            text = open(os.path.join(outdir, 'port4', rel), encoding='utf-8').read()
            lines = text.split('\n')[:-1] if text.endswith('\n') else text.split('\n')
            for n, line in x87_table_findings(lines):
                found['x87-table'].append((rel, n, line.strip()[:120]))
            for n, line in enumerate(lines, 1):
                if any(rx.search(line) for rx in list(RULES.values()) + [names]):
                    found['x87-table'].append((rel, n, line.strip()[:120]))
            continue
        gram = next((rx for p, rx in EDITION_GRAMMAR.items() if fnmatch.fnmatch(rel, p)), None)
        if gram is not None:
            for n, line in enumerate(open(os.path.join(outdir, 'port4', rel), encoding='utf-8').read().split('\n'), 1):
                if not gram.fullmatch(line) or any(rx.search(line) for rx in list(RULES.values()) + [names]):
                    found['edition'].append((rel, n, line.strip()[:120]))
            continue
        if rel.startswith('tools/editions/'):
            found['edition'].append((rel, 0, 'not an edition map, pin or manifest file'))
            continue
        if rel.startswith('tools/') and rel.endswith('.py'):
            # gen-io (DM 2026-12-07): tool output is the same bytes on every OS: every text-mode output open names
            # newline and encoding, and path labels go through genio.path_label (a hand split on '/' misses Windows paths)
            script = open(os.path.join(outdir, 'port4', rel), encoding='utf-8').read()
            for n in text_writes(script):
                found['gen-io'].append((rel, n, script.split('\n')[n - 1].strip()[:120]))
            for n, line in enumerate(open(os.path.join(outdir, 'port4', rel), encoding='utf-8').read().split('\n'), 1):
                if gen_io_bad(line):
                    found['gen-io'].append((rel, n, line.strip()[:120]))
        raw = open(os.path.join(outdir, 'port4', rel), 'rb').read()
        try:
            text = raw.decode('utf-8')
        except UnicodeDecodeError:
            if not any(fnmatch.fnmatch(rel, p) for p in BINARY_OK):
                found['binary'].append((rel, 0, 'not UTF-8 text and not an allowed asset type'))
            continue
        # DirectSound model v0a / v0 (DM 2026-12-06): parity replays only, never in a release build: every variant, match
        # arm and parse arm naming them sits right under #[cfg(not(feature = "release"))] (sim/release = the player's build)
        if rel == 'sim/src/dsmodel.rs':
            ls = text.split('\n')
            for n, line in enumerate(ls, 1):
                if re.search(r'^\s*(V0a?,|Version::V0a? =>|"v0a?" =>)', line) and 'cfg(not(feature = "release"))' not in ls[n - 2]:
                    found['dsmodel_v0'].append((rel, n, line.strip()[:120]))
        env_rule(outdir, rel, text, diag, found)
        perf = any(fnmatch.fnmatch(rel, p) for p in PERF_FILES)
        for n, line in enumerate(text.split('\n'), 1):
            for name, rx in list(RULES.items()) + [('names', names)] + (list(PERF_RULES.items()) if perf else []):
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
    if len(sys.argv) < 2 or sys.argv[1].startswith('-'):   # a switch was once taken for the output folder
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
    content_check(gen)
    logos = [rel for rel in keep if is_owners_logo(rel, os.path.getsize(os.path.join(PORT4, rel)))]
    if logos:
        sys.exit('pictures of the game\'s logo belong to its owners, nothing exported: ' + ', '.join(logos))
    bad = [(rel, bears_original(rel, open(os.path.join(PORT4, rel), encoding='utf-8').read())) for rel in keep if rel.endswith('.rs') and not left_empty(rel)]
    bad = [(rel, why) for rel, why in bad if why]
    if bad:
        sys.exit('translated code in files no list names:\n' + '\n'.join('  %s: %s' % b for b in bad))
    d = committed(set(keep))
    if d and '--allow-dirty' not in sys.argv[2:]:
        sys.exit('uncommitted changes in exported files (commit first): ' + ', '.join(d[:10]))
    if os.path.exists(outdir) and os.listdir(outdir):
        sys.exit('%s exists and is not empty' % outdir)
    for rel in keep:
        dst = os.path.join(outdir, 'port4', rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        if left_empty(rel):
            open(dst, 'w', encoding='utf-8', newline='\n').write(IN_THEIR_PLACE)
        else:
            shutil.copy2(os.path.join(PORT4, rel), dst)
    # tree manifest: tools/build_game.py checks it before a build (a damaged or edited tree stops early)
    import hashlib
    rows = ['%s  %s' % (hashlib.sha256(open(os.path.join(outdir, 'port4', r), 'rb').read()).hexdigest(), r) for r in sorted(keep)]
    open(os.path.join(outdir, 'port4', 'tree.sha256'), 'w', encoding='utf-8', newline='\n').write('\n'.join(rows) + '\n')
    found = lint(outdir, keep)
    if '--release-bin' in sys.argv[2:]:
        rb = sys.argv[sys.argv.index('--release-bin') + 1]
        found['release-bin'].extend(release_bin(rb, diag_names(os.path.join(outdir, 'port4'))))
        found = collections.defaultdict(list, {k: v for k, v in found.items() if v})
    print('left empty (tests against the original): %d' % sum(map(left_empty, keep)))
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
