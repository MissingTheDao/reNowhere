#!/usr/bin/env python3
"""build_game.py (option C): builds the game on the player's machine from the shipped source tree (port4) and the
player's own bugs.exe: fetch the pinned tools (tools/build_tools.json, official sources, sha256 checked) into CACHE,
unpack, install the pinned Rust toolchain inside CACHE, decompile (tools/decompile_game.py), generate (tools/gen_game.py),
cargo build, install the binaries into OUTDIR. Nothing outside CACHE / OUTDIR is changed (no PATH, no registry).
Usage: build_game.py --exe EXE --cache CACHE --out OUTDIR [--delete-cache] [--jobs N] [--only STAGE ...] [--tool NAME=DIR ...]
       build_game.py --check-tools [--tool NAME=DIR ...]
Protocol on stdout: `STAGE <name> start|done|skip`, `PROGRESS <name> <done> <total> <text>`, `ERROR <text>` (exit 1),
`BUILD <build id>` (exit 0), `TOOL <name> ok|warn|error <version> <text>` (a player's own tool, checked),
`MISSING <file> <sha256> <url>` (a download that failed: the file to put into CACHE/downloads by hand).
Child output: CACHE/logs/<stage>.log.
Own tools (0.2.5): `--tool ghidra=DIR` (or RENOWHERE_TOOL_GHIDRA=DIR) uses the player's own tool instead of the pinned
download; names: ghidra, java, rust (a toolchain folder with bin/rustc and bin/cargo), on Windows also python,
llvm-mingw, cmake. tools/own_tools.py checks each; a version other than the pin is allowed with a warning. Offline: a
file in CACHE/downloads whose sha256 matches the pin is used without downloading.
Drafted by the local model from a spec (stage list, protocol, keys); rewritten in review (tool names / roots, keys
chained to their inputs, env carried between stages, exec bits, logs appended, build id kept on skip)."""
import argparse, hashlib, json, os, shlex, shutil, subprocess, sys, tarfile, time, zipfile

# the example folder of the messages that ask for a plain data folder (per system; launcher build::PLAIN_EXAMPLE)
PLAIN_EXAMPLE = 'C:\\Games\\reNowhere' if os.name == 'nt' else '~/Games/reNowhere'

# the embeddable Python of the Windows build (python313._pth) does not put the script's folder on sys.path (N150 test of
# 9078e3a: "No module named 'own_tools'")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import own_tools

PORT4 = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WIN = os.name == 'nt'


def remap_rustflags(env, prefixes):
    """CARGO_ENCODED_RUSTFLAGS (0x1f between flags: paths may hold spaces): the caller's flags (CARGO_ENCODED_RUSTFLAGS,
    else RUSTFLAGS split at white space, as cargo does) followed by one --remap-path-prefix=<path>=<name> per prefix"""
    enc = env.get('CARGO_ENCODED_RUSTFLAGS')
    flags = [f for f in enc.split('\x1f') if f] if enc else env.get('RUSTFLAGS', '').split()
    return '\x1f'.join(flags + ['--remap-path-prefix=%s=%s' % (os.path.abspath(p), n) for p, n in prefixes if p])


def plain_user_base(env=None):
    """Windows: the folder the target fallback goes under: %LOCALAPPDATA% when plain (ASCII, no space, not a drive's
    root), else %ProgramData%, else C:\\ProgramData; never a drive's root (rule of 2026-12-06)"""
    env = os.environ if env is None else env
    for k in ('LOCALAPPDATA', 'ProgramData'):
        p = env.get(k, '')
        if p and p.isascii() and ' ' not in p and len(p.rstrip('\\/')) > 3:
            return p
    return 'C:\\ProgramData'
OS = 'windows' if WIN else 'linux'
EXT = '.exe' if WIN else ''
HOST = 'x86_64-pc-windows-gnullvm' if WIN else 'x86_64-unknown-linux-gnu'


# Linux (0.4.1): game, launcher and SDL3 are linked for this C library version, so they run on every distribution from
# 2020 on. Never below 2.29: older targets bind the old pow / exp / log, whose last bit can differ.
GLIBC = '2.31'
SDL_LIB = 'libSDL3.so.0'


def install_hint(what, release='/etc/os-release'):
    """`what` ('cc', 'curl') as an install command for this distribution, '' when it is not a known one"""
    cmds = {'arch': 'sudo pacman -S --needed ', 'fedora': 'sudo dnf install ', 'debian': 'sudo apt install '}
    pkgs = {'curl': 'curl', 'cc': {'debian': 'gcc libc6-dev'}.get}
    try:
        with open(release, encoding='utf-8', errors='replace') as f:
            v = dict(l.strip().split('=', 1) for l in f if '=' in l)
    except OSError:
        return ''
    ids = ' '.join(v.get(k, '').strip('"\'') for k in ('ID', 'ID_LIKE')).split()
    if 'steamos' in ids:   # Arch below, but its system is read-only and an update removes what was installed
        return ''
    for d in ('arch', 'fedora', 'debian'):
        if d in ids or d == 'debian' and 'ubuntu' in ids:
            p = pkgs[what] if isinstance(pkgs[what], str) else pkgs[what](d, 'gcc')
            return ' (%s%s)' % (cmds[d], p)
    return ''


# Windows: the longest cache folder that leaves room for the build's longest path below it (launcher build::MAX_CACHE is the
# same, and moves the build elsewhere; this check is for this script started by hand)
MAX_CACHE = 98


def verbatim(path, windows=None):
    """Windows: the \\\\?\\ form of an absolute path, which may be longer than 259 characters"""
    if not (WIN if windows is None else windows) or path.startswith('\\\\?\\'):
        return path
    return '\\\\?\\UNC\\' + path[2:] if path.startswith('\\\\') else '\\\\?\\' + path


def left_out(name, tool):
    """an entry of a tool's archive that the build does not need (build_tools.json `leave_out`: folders below the archive's
    one top folder): the longest names of Ghidra's archive are there"""
    rest = name.replace('\\', '/').partition('/')[2]
    return any(rest.startswith(p) for p in tool.get('leave_out', ()))


# downloads over HTTPS only, redirects included (QA S4, 2026-12-02; every file is sha256-checked as well)
CURL_HTTPS = ['--proto', '=https', '--proto-redir', '=https']


def say(*a):
    print(*a, flush=True)


def dir_size(d):
    """the bytes of the files below `d` (links not followed)"""
    n = 0
    for root, _dirs, files in os.walk(d):
        for f in files:
            try:
                n += os.lstat(os.path.join(root, f)).st_size
            except OSError:
                pass
    return n


def build_path(path, short, windows):
    """(the form of `path` the build uses, None) or (None, the offending character). Windows: a path with a non-ASCII
    character goes through its 8.3 short form (N150 S5-10, 2026-12-02: "Bob’s" reached SDL's CMake + mingw32-make as
    "Bobâ€™s" and the build failed; analyzeHeadless.bat broke the same way on an umlaut); without a plain-ASCII short
    form the build cannot run there. Elsewhere, and for plain-ASCII paths, the path as it is."""
    if not windows or path.isascii():
        return path, None
    if short and short.isascii():
        return short, None
    return None, next(ch for ch in path if not ch.isascii())


def build_safe(path):
    """build_path for an existing folder or file, stopping the build with the character named"""
    import decompile_game
    use, bad = build_path(os.path.abspath(path), decompile_game.short_path(os.path.abspath(path)), WIN)
    if use is None:
        raise Fail("The data folder's path contains the character \"%s\" (U+%04X), which the build tools cannot use: %s\n"
                   "Move reNowhere's data folder to a folder without it (e.g. %s)." % (bad, ord(bad), path, PLAIN_EXAMPLE))
    return use


def cargo_flags():
    """the game build's cargo flags; part of the cargo stage key, so a change rebuilds (2026-11-30: a flag change was
    skipped and the old binaries installed). sim/release: the diagnostic env switches compiled out; stripped binaries
    (release plan: debug env hooks off, binaries stripped)."""
    return ['--features', 'sim/release' + (',sdl3-sys/build-from-source-static' if WIN else ''),
            '--config', 'profile.release.strip=true']


class Fail(Exception):
    pass


def rmtree_rw(path, ignore_errors=False):
    """shutil.rmtree that also deletes read-only files (Windows refuses those; the disc stores and the game folder's
    hard links into them are read-only, and a copied game file can keep the mode: N150 rc1 2026-12-02 WinError 5)"""
    import stat
    def fix(func, p, _exc):
        try:
            # the file (Windows: its read-only attribute) and its folder (POSIX: a read-only folder refuses the unlink)
            os.chmod(os.path.dirname(p) or '.', stat.S_IRWXU)
            os.chmod(p, stat.S_IRWXU if os.path.isdir(p) else stat.S_IWRITE | stat.S_IREAD)
            func(p)
        except OSError:
            if not ignore_errors:
                raise
    if sys.version_info >= (3, 12):
        shutil.rmtree(path, onexc=fix)
    else:
        shutil.rmtree(path, onerror=fix)


# seconds per function the decompiler gets: the first run, the second run of the same build, a later Retry (slowest seen: under 40)
DECOMPILE_SECONDS = (120, 600, 1800)

class DecompileDiffers(Fail):
    """the generation failed because of the decompile (its sources differ from the release's or a reference patch does
    not fit it): a new decompile may succeed; every other failure is reported at once (review 2026-12-01)"""


def pins(cfg):
    """the pinned versions an own tool is compared with (build_tools.json `version`, the Rust toolchain, the host)"""
    p = {'rust': cfg['rust_toolchain'], 'host': HOST}
    for logical, by_os in own_tools.LOGICAL.items():
        t = cfg['tools'].get(by_os.get(OS, ''))
        if t and 'version' in t:
            p[logical] = t['version']
    return p


def sha_file(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()


def source_key():
    """the port's own sources (everything cargo compiles that is not generated): an update that changes only them must
    rebuild (review 2026-11-30 B1). The generated sources are covered by the gen key."""
    gen = {l.split(None, 1)[1].strip() for l in open(os.path.join(PORT4, 'tools', 'ghidra', 'gen.sha256')) if l.strip()}
    rows = []
    for root, dirs, files in os.walk(PORT4):
        dirs[:] = sorted(d for d in dirs if d not in ('target', '.git', 'gen'))
        for f in sorted(files):
            if f.endswith(('.rs', '.toml', '.rgba', '.png', '.ttf', '.tsv', '.txt')) or f == 'Cargo.lock':
                rel = os.path.relpath(os.path.join(root, f), PORT4).replace(os.sep, '/')
                if rel not in gen:
                    rows.append((rel, sha_file(os.path.join(root, f))))
    return key_of('sources', rows)


def gen_matches(manifest):
    """the generated sources in the tree are exactly the ones `manifest` lists (sha256  path, relative to port4)"""
    try:
        rows = [l.split(None, 1) for l in open(manifest, encoding='utf-8') if l.strip()]
    except OSError:
        return False
    if not rows:
        return False
    for sha, rel in rows:
        p = os.path.join(PORT4, rel.strip())
        if not os.path.isfile(p) or sha_file(p) != sha:
            return False
    return True


def key_of(*parts):
    return hashlib.sha256(json.dumps(parts, sort_keys=True).encode()).hexdigest()


class HandFile:
    """a pinned file the player puts into the downloads folder while the setup downloads it: looked at when its size is right
    and it has changed since the last look"""
    def __init__(self, path, tool):
        self.path, self.tool, self.last, self.found = path, tool, None, False

    def ready(self):
        try:
            st = os.stat(self.path)
            now = (st.st_size, st.st_mtime_ns)
            if self.tool.get('size') not in (None, st.st_size) or now == self.last:
                return False
            self.found = sha_file(self.path) == self.tool['sha256']
            self.last = now
        except OSError:   # not there, or the browser still holds it
            return False
        return self.found


class Build:
    def __init__(self, a):
        self.a = a
        # every build path in its plain-ASCII form (build_safe; short names exist only for existing folders)
        os.makedirs(os.path.abspath(a.cache), exist_ok=True)
        os.makedirs(os.path.abspath(a.out), exist_ok=True)
        self.cache_long = os.path.abspath(a.cache)   # as the player chose it (target_dir decides on this form)
        self.cache = build_safe(a.cache)
        # the output folder and the exe are only read and written by Python (Unicode-safe): as they are
        self.out = os.path.abspath(a.out)
        self.exe = os.path.abspath(a.exe)
        global PORT4
        PORT4 = build_safe(PORT4)   # the source tree (its build scripts and the generated sources)
        self.logs = os.path.join(self.cache, 'logs')
        os.makedirs(self.logs, exist_ok=True)
        cfg = json.load(open(os.path.join(PORT4, 'tools', 'build_tools.json')))
        self.rust = cfg['rust_toolchain']
        self.tools = {n: t for n, t in cfg['tools'].items() if OS in t['os']}
        self.toolchain = '%s-%s' % (self.rust, HOST)
        # Linux: the package's own SDL3 (--sdl). With it the game is linked by the pinned Zig and needs no compiler and no
        # SDL3 on the system; without it (a build from the bare source tree) by the system's cc against the system's SDL3
        self.sdl = os.path.abspath(a.sdl) if a.sdl and not WIN else None
        if not self.sdl:
            self.tools.pop('zig-linux', None)
        try:
            self.own_paths = own_tools.parse(a.tool, os.environ, OS)
        except ValueError as e:
            raise Fail(str(e))
        self.pins = pins(cfg)
        self.own = {}   # pin name -> own_tools.Result of the player's own tool (checked in preflight)
        self.state_path = os.path.join(self.cache, 'state.json')
        try:
            self.state = json.load(open(self.state_path))
        except (OSError, ValueError):
            self.state = {}
        self.exe_sha = None
        self.build_id = self.state.get('build_id')

    # helpers
    def save(self):
        json.dump(self.state, open(self.state_path + '.new', 'w', newline='\n', encoding='utf-8'))
        os.replace(self.state_path + '.new', self.state_path)

    def root(self, name):
        if name in self.own:
            return self.own[name].root
        d = os.path.join(self.cache, 'tools', name)
        e = os.listdir(d)
        return os.path.join(d, e[0]) if len(e) == 1 and os.path.isdir(os.path.join(d, e[0])) else d

    def has(self, name):
        return name in self.own or os.path.isdir(os.path.join(self.cache, 'tools', name))

    def fetched(self):
        """the pinned tools this build downloads: all but the player's own"""
        return {n: t for n, t in self.tools.items() if n not in self.own}

    def own_rust(self):
        r = self.own.get(own_tools.LOGICAL['rust'][OS])
        return r.root if r else None

    def own_cc(self):
        """the C compiler of the player's own linker folder, None when there is none or it is a Zig"""
        r = self.own.get('zig-linux')
        return own_tools.cc_in(r.root) if r and not os.path.isfile(os.path.join(r.root, 'zig')) else None

    def linker(self):
        """Linux: the program that links the game: the player's own cc, the (own or pinned) Zig through a small script for
        our C library version, or None = Rust's default, the system's cc"""
        if WIN:
            return None
        if self.own_cc():
            return self.own_cc()
        if not self.sdl or not self.has('zig-linux'):   # the system's SDL3 needs the system's C library: no Zig for it
            return None
        sh = os.path.join(self.cache, 'zcc')   # the name matters: rustc takes a program not named like a C compiler for a bare ld
        text = '#!/bin/sh\nexec %s cc -target x86_64-linux-gnu.%s "$@"\n' % (shlex.quote(os.path.join(self.root('zig-linux'), 'zig')), GLIBC)
        if not os.path.isfile(sh) or open(sh, encoding='utf-8').read() != text:
            with open(sh + '.new', 'w', newline='\n', encoding='utf-8') as f:
                f.write(text)
            os.chmod(sh + '.new', 0o755)
            os.replace(sh + '.new', sh)
        return sh

    def link_env(self, e):
        """env() on Linux: the linker, and the package's SDL3 for linking and (rpath) beside the installed game"""
        ld = self.linker()
        if ld:
            e['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER'] = ld
            e['ZIG_GLOBAL_CACHE_DIR'] = e['ZIG_LOCAL_CACHE_DIR'] = os.path.join(self.cache, 'zig-cache')
        if self.sdl:
            e['SDL3_NO_PKG_CONFIG'] = '1'   # the system's SDL3, if there is one, stays out of it
            flags = [f for f in e.get('CARGO_ENCODED_RUSTFLAGS', '').split('\x1f') if f]
            flags += ['-Lnative=' + os.path.join(self.cache, 'sdl'), '-Clink-arg=-Wl,-rpath,$ORIGIN/lib']
            e['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)

    def link_id(self):
        """what the cargo stage key records of the linking (nothing on Windows and in a build with the system's tools)"""
        if WIN or not (self.sdl or self.own_cc()):
            return []
        return [self.tool_id('linker') if self.linker() else 'cc', GLIBC, sha_file(self.sdl) if self.sdl else '']

    def tool_id(self, logical):
        """what a stage key records of a tool: the pin's sha256, or the own tool's folder and version"""
        n = own_tools.LOGICAL[logical][OS]
        return ('own', self.own[n].root, self.own[n].version) if n in self.own else self.tools[n]['sha256']

    def target_dir(self):
        """cargo's target dir. The sdl3 build script's link path breaks at a space (N150 c-test 6: "C:\\cold cache"), and
        an 8.3 short form did not survive cargo; so on Windows a cache path with a space (or, before its short form is taken,
        a non-ASCII character) uses <base>\\reNowhere\\target-<hash of the cache path>, base = %LOCALAPPDATA% when plain,
        else %ProgramData% (0.4.0, rule of 2026-12-06: no folders directly under a drive's root; the launcher's plain_user_base)."""
        t = os.path.join(self.cache, 'target')
        if not WIN or (' ' not in self.cache_long and self.cache_long.isascii()):
            return t
        # review B5: one folder per cache (a hash of its path), so one install's cleanup never deletes another's target
        tag = hashlib.sha256(self.cache_long.lower().encode('utf-8')).hexdigest()[:8]
        return os.path.join(plain_user_base(), 'reNowhere', 'target-' + tag)

    def env(self):
        e = dict(os.environ)
        e['CARGO_HOME'] = os.path.join(self.cache, 'cargo')   # the crate downloads stay in the cache, also with own Rust
        e['CARGO_TARGET_DIR'] = self.target_dir()
        e['RENOWHERE_DECOMP'] = self.decomp()   # tools/gen_game.py reads the decompile there
        rust = self.own_rust()
        if rust:
            # the player's toolchain first on PATH; their RUSTUP_HOME / RUSTUP_TOOLCHAIN stay (a rustup proxy folder)
            paths = [os.path.join(rust, 'bin')]
            e['RUSTC'] = os.path.join(rust, 'bin', 'rustc' + EXT)
        else:
            e['RUSTUP_HOME'] = os.path.join(self.cache, 'rustup')
            e.pop('RUSTUP_TOOLCHAIN', None)
            paths = [os.path.join(e['CARGO_HOME'], 'bin')]
        if WIN:
            for n in ('llvm-mingw', 'cmake-windows'):
                if self.has(n):
                    paths.append(os.path.join(self.root(n), 'bin'))
        e['PATH'] = os.pathsep.join(paths + [e.get('PATH', '')])
        # A9 (0.4.0): no player paths in the built programs (the game exe held 418 absolute data-folder paths, which can
        # carry the Windows user name and made every build's hash differ); the paths' order: later remaps win
        prefixes = [(os.path.expanduser('~'), 'home'), (self.cache, 'cache'), (e['CARGO_HOME'], 'cargo')]
        if e.get('RUSTUP_HOME'):
            prefixes.append((e['RUSTUP_HOME'], 'rustup'))
        if rust:
            prefixes.append((rust, 'rust'))
        prefixes += [(e['CARGO_TARGET_DIR'], 'target'), (PORT4, 'renowhere')]
        e['CARGO_ENCODED_RUSTFLAGS'] = remap_rustflags(e, prefixes)
        e.pop('RUSTFLAGS', None)
        if not WIN:
            self.link_env(e)
        jdk = 'jdk-windows' if WIN else 'jdk-linux'
        if self.has(jdk):
            e['JAVA_HOME'] = self.root(jdk)
        return e

    def run(self, cmd, stage, cwd=None, ok=()):
        log = os.path.join(self.logs, stage + '.log')
        with open(log, 'a', newline='\n', encoding='utf-8', errors='replace') as f:
            f.write('\n$ %s\n' % ' '.join(cmd))
            f.flush()
            r = subprocess.run(cmd, stdout=f, stderr=subprocess.STDOUT, env=self.env(), cwd=cwd)
        if r.returncode and r.returncode not in ok:
            raise Fail('%s failed (exit %d), see %s' % (stage, r.returncode, log))
        return r.returncode

    def staged(self, name, key, fn, have=None):
        """run fn unless the stage's key is recorded and (`have`) its output is still there (2026-11-30: the source tree
        can be a fresh copy, e.g. the AppImage's, while the cache says gen was done)"""
        if key is not None and self.state.get(name) == key and (have is None or have()):
            say('STAGE', name, 'skip')
            return
        say('STAGE', name, 'start')
        if name in self.state:   # a stage that reruns is not done until it finishes (review B2: a killed run is redone)
            del self.state[name]
            self.save()
        open(os.path.join(self.logs, name + '.log'), 'w', newline='\n', encoding='utf-8').close()
        t0 = time.time()
        fn()
        if key is not None:
            self.state[name] = key
            self.save()
        say('STAGE', name, 'done', '%.0fs' % (time.time() - t0))

    def edition(self):
        """the exe's edition (tools/edition.py), None when unsupported"""
        sys.path.insert(0, os.path.join(PORT4, 'tools'))
        import edition
        return edition.identify(self.exe)

    def manifest(self):
        """the edition's reference list of generated sources (tools/gen_game.py manifest_of)"""
        ed = self.edition()
        return os.path.join(PORT4, 'tools', 'ghidra', 'gen.sha256') if ed == 'us16' else \
            os.path.join(PORT4, 'tools', 'editions', 'gen.%s.sha256' % ed)

    # stages
    def check_own(self):
        """the player's own tools: checked and reported (TOOL lines, logs/tools.log); an unusable one stops the build,
        a version other than the pin is used with a warning"""
        with open(os.path.join(self.logs, 'tools.log'), 'w', newline='\n', encoding='utf-8') as f:
            for r in own_tools.check_all(self.own_paths, self.pins, OS):
                say(r.line())
                f.write('%s: %s (%s) %s version %s %s\n' % (r.name, r.path, r.root, r.status, r.version, r.text))
                if r.status == 'error':
                    raise Fail('your own %s (%s): %s' % (r.name, r.path, r.text))
                self.own[own_tools.LOGICAL[r.name][OS]] = r

    def preflight(self):
        self.check_own()
        if WIN and len(self.cache) > MAX_CACHE:
            raise Fail("the build folder's path is too long for Windows (%d characters, at most %d work): %s\n"
                       'Use a shorter one, for example %s' % (len(self.cache), MAX_CACHE, self.cache, PLAIN_EXAMPLE))
        free = shutil.disk_usage(self.cache).free
        # the target folder of an earlier (failed) build is reused or overwritten by cargo: its size counts as free (N150
        # S5-10: after a failed build, every retry stopped at "4.4 GiB, 5 GiB needed"); only when it is on the same drive
        t = self.target_dir()
        try:
            if os.path.isdir(t) and os.stat(t).st_dev == os.stat(self.cache).st_dev:
                free += dir_size(t)
        except OSError:
            pass
        if free < 5 << 30:
            raise Fail('not enough free disk space in %s: %.1f GiB, 5 GiB needed' % (self.cache, free / (1 << 30)))
        if not os.path.isfile(self.exe):
            raise Fail('bugs.exe not found: %s' % self.exe)
        self.exe_sha = sha_file(self.exe)
        if self.edition() is None:
            raise Fail('unsupported bugs.exe (sha256 %s); this build needs the US v1.6 or Europe v1.0 executable' % self.exe_sha)
        tree = os.path.join(PORT4, 'tree.sha256')
        if os.path.isfile(tree):   # the shipped tree (export_public.py); a developer tree has none
            bad = [rel for h, rel in (l.split('  ', 1) for l in open(tree, encoding='utf-8').read().split('\n') if l)
                   if not os.path.isfile(os.path.join(PORT4, rel)) or sha_file(os.path.join(PORT4, rel)) != h]
            if bad:
                # review 2026-12-01: drop the launcher's sync marker of this copy, so the next start copies it again
                marker = os.path.join(os.path.dirname(PORT4), '.tree.sha256')
                if os.path.isfile(marker):
                    os.remove(marker)
                raise Fail('the source files are damaged or changed (%d files, first: %s); start reNowhere again to repair them, or reinstall it' % (len(bad), bad[0]))
        if self.sdl and not os.path.isfile(self.sdl):
            raise Fail('SDL3 is missing from the package (%s); download reNowhere again' % self.sdl)
        # Linux without the package's SDL3 and without an own linker: the system's cc links. curl: only when something is
        # downloaded (fetch). Nothing else of the system is used but Python (0.4.0 also asked for tar, cmake, pkg-config)
        if not WIN and not self.sdl and not self.own_cc() and not shutil.which('cc'):
            raise Fail('missing program: cc, a C compiler; install it%s, or use the AppImage, which needs none' % install_hint('cc'))

    def fetch(self):
        dl = os.path.join(self.cache, 'downloads')
        os.makedirs(dl, exist_ok=True)
        rows = self.missing(dl)   # the list with the links is there from the start: a player can fetch a file with the browser
        self.write_missing(dl, rows)
        for name, t in list(self.fetched().items()):
            target = os.path.join(dl, os.path.basename(t['url']))
            if os.path.exists(target) and sha_file(target) == t['sha256']:
                continue
            part = target + '.part'
            size = t.get('size', 0)
            if size and os.path.isfile(part) and os.path.getsize(part) >= size:   # stopped between the last byte and the check
                if sha_file(part) == t['sha256']:
                    os.replace(part, target)
                    continue
                os.remove(part)
            # Windows: always the launcher's downloader (launcher/src/net.rs: Windows' curl.exe, or WinHTTP where there is none).
            # curl from here: Linux, and this script started by hand
            own = os.environ.get('RENOWHERE_FETCH') if WIN else None
            if not own and not shutil.which('curl'):
                if self.without_zig(name):
                    continue
                self.offline(dl, '%s: no curl to download it%s' % (name, '' if WIN else install_hint('curl')))
            cmd = [own, '--download', t['url'], part] if own else \
                ['curl', '-L', *CURL_HTTPS, '--fail', '--retry', '3', '-C', '-', '-s', '-S', '-o', part, t['url']]
            if name == 'zig-linux':   # there may be a way without it (without_zig): a dead connection is given up soon
                cmd[1:1] = ['--connect-timeout', '15', '--speed-limit', '1000', '--speed-time', '30']
            by_hand = HandFile(target, t)
            part_size = lambda: os.path.getsize(part) if os.path.exists(part) else 0
            empty, fresh = 0, part_size() == 0
            while True:   # a broken download goes on with its part as long as every attempt brings something
                before = part_size()
                p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                while p.poll() is None:
                    say('PROGRESS fetch %d %d %s' % (part_size(), size, name))
                    if by_hand.ready():
                        import decompile_game
                        decompile_game.kill_tree(p)   # Windows: the launcher's curl.exe with it
                        p.wait()
                        break
                    time.sleep(1)
                with p.stderr:
                    err = p.stderr.read().decode(errors='replace').strip()[:200]
                if by_hand.found:
                    break
                if not p.returncode:
                    if sha_file(part) == t['sha256']:
                        break
                    # a part from another time or another file: once more from the start
                    os.remove(part)
                    if fresh:
                        self.offline(dl, '%s: the download does not match its checksum' % name)
                    fresh, empty = True, 0
                    continue
                empty = 0 if part_size() > before else empty + 1
                if empty >= (3 if own else 1):   # curl retries by itself
                    break
            if by_hand.found:
                say('PROGRESS fetch %d %d %s' % (size, size, name))
                if os.path.exists(part):
                    os.remove(part)
                continue
            if p.returncode:
                if self.without_zig(name):
                    continue
                self.offline(dl, '%s: download failed (exit %d: %s)' % (name, p.returncode, err))
            os.replace(part, target)
        if os.path.isfile(os.path.join(dl, 'MISSING.txt')):
            os.remove(os.path.join(dl, 'MISSING.txt'))

    def without_zig(self, name):
        """Zig could not be downloaded: the system's cc, when there is one, links the game instead (with the package's SDL3).
        Everyone who built 0.4.0 has a cc and every other tool already, so their update also works without a network. Only for a failed download: a file with a wrong checksum stops the build"""
        if name != 'zig-linux' or not shutil.which('cc'):
            return False
        del self.tools[name]
        say('TOOL linker warn cc Zig could not be downloaded, so your system\'s C compiler links the game instead.')
        return True

    def missing(self, dl):
        """(file, sha256, URL) of every pinned download that is not in the downloads folder"""
        rows = []
        for name, t in self.fetched().items():
            f = os.path.join(dl, os.path.basename(t['url']))
            if not (os.path.isfile(f) and sha_file(f) == t['sha256']):
                rows.append((os.path.basename(t['url']), t['sha256'], t['url']))
        return rows

    @staticmethod
    def write_missing(dl, rows):
        with open(os.path.join(dl, 'MISSING.txt'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('You can fetch these files with your browser and put them into this folder:\n%s\n'
                    'A running setup goes on with a file as soon as it is here; after an error press Retry.\n'
                    'Each must match its sha256.\n\n' % dl)
            for r in rows:
                f.write('%s\n  sha256 %s\n  from   %s\n\n' % r)

    def offline(self, dl, why):
        """a download failed: list every pinned file still missing (MISSING lines and downloads/MISSING.txt: name,
        sha256, official URL), so the player can fetch them elsewhere and put them into the downloads folder, then stop"""
        rows = self.missing(dl)
        self.write_missing(dl, rows)
        for r in rows:
            say('MISSING', *r)
        raise Fail('%s. Without a download: put the files listed in %s into %s, or use your own tools; then build again'
                   % (why, os.path.join(dl, 'MISSING.txt'), dl))

    def unpack(self):
        tools = self.fetched()
        for i, (name, t) in enumerate(tools.items()):
            say('PROGRESS unpack %d %d %s' % (i, len(tools), name))
            src = os.path.join(self.cache, 'downloads', os.path.basename(t['url']))
            dest = verbatim(os.path.join(self.cache, 'tools', name))
            rmtree_rw(dest, ignore_errors=True)
            os.makedirs(dest)
            if t['unpack'] == 'zip':
                with zipfile.ZipFile(src) as z:
                    for m in z.infolist():
                        if os.path.isabs(m.filename) or '..' in m.filename.replace('\\', '/').split('/'):
                            raise Fail('%s: unsafe path in the archive: %s' % (name, m.filename))
                        if left_out(m.filename, t):
                            continue
                        z.extract(m, dest)
                        mode = (m.external_attr >> 16) & 0o777
                        if mode & 0o111 and not WIN:
                            os.chmod(os.path.join(dest, m.filename), mode)
            elif t['unpack'] in ('tar.gz', 'tar.xz'):
                try:
                    tf = tarfile.open(src)
                except (tarfile.ReadError, tarfile.CompressionError) as e:   # e.g. a Python built without lzma
                    raise Fail('%s: this Python cannot unpack %s (%s)' % (name, os.path.basename(src), e))
                with tf:
                    try:
                        tf.extractall(dest, filter='data')
                    except TypeError:   # Python without extraction filters (before 3.12 / 3.11.4 / 3.10.12 / 3.9.17)
                        for m in tf.getmembers():
                            if os.path.isabs(m.name) or '..' in m.name.replace('\\', '/').split('/') or m.issym() and \
                                    (os.path.isabs(m.linkname) or '..' in m.linkname.split('/')) or m.islnk() or m.isdev():
                                raise Fail('%s: unsafe entry in the archive: %s' % (name, m.name))
                        tf.extractall(dest)
            else:
                shutil.copy(src, dest)
                os.chmod(os.path.join(dest, os.path.basename(src)), 0o755)

    def rustup(self):
        init = os.path.join(self.root('rustup-windows' if WIN else 'rustup-linux'), 'rustup-init' + EXT)
        self.run([init, '-y', '--no-modify-path', '--default-toolchain', 'none', '--profile', 'minimal'], 'rust')
        rustup = os.path.join(self.cache, 'cargo', 'bin', 'rustup' + EXT)
        self.run([rustup, 'toolchain', 'install', self.toolchain, '--profile', 'minimal'], 'rust')
        if not WIN:
            self.run([rustup, 'component', 'add', 'llvm-tools', '--toolchain', self.toolchain], 'rust')

    def decomp(self):
        """the decompile lives in the cache (next to its stage record), not beside the source tree"""
        return os.path.join(self.cache, 'decomp')

    def drop_decompile(self):
        """a decompile that did not generate the reference sources: its record and folder go, the next run makes a new one"""
        for k in ('decompile', 'gen', 'decompile_note'):
            self.state.pop(k, None)
        self.save()
        rmtree_rw(self.decomp(), ignore_errors=True)

    def decompile(self):
        """one fresh decompile. Its manifest result (tools/ghidra/decomp.sha256, a diagnostic) is kept for the error
        report; whether the decompile is usable is decided by the generated sources (gen, hotfix 0.2.4)"""
        # a slow PC can need longer for a function than the first limit: again with more time, and a Retry starts with the longest.
        # Until every function is decompiled the stage is not recorded as done
        limits = DECOMPILE_SECONDS[-1:] if self.state.get('decompile_slow') else DECOMPILE_SECONDS[:-1]
        for i, limit in enumerate(limits):
            rmtree_rw(self.decomp(), ignore_errors=True)
            if self.run([sys.executable, 'tools/decompile_game.py', '--ghidra', self.root('ghidra'), '--exe', self.exe,
                         '--work', self.decomp(), '--limit', str(limit)], 'decompile', PORT4, ok=(6,)) != 6:
                break
            self.state['decompile_slow'] = True
            self.save()
            if i + 1 == len(limits):
                raise Fail('the decompiler could not finish every function within %d minutes each. Close other programs and try again: '
                           '%s %d minutes (log: %s)' % (limit // 60, 'this was the longest limit,' if limit == DECOMPILE_SECONDS[-1] else 'the next try allows', DECOMPILE_SECONDS[-1] // 60, os.path.join(self.logs, 'decompile.log')))
            say('PROGRESS decompile %d %d this PC needs more time for some functions, trying again' % (i + 1, len(limits)))
        notes = [l.strip() for l in open(os.path.join(self.logs, 'decompile.log'), encoding='utf-8', errors='replace')
                 if l.startswith(('decompile differs from the reference', 'decompile matches the reference'))]
        self.state['decompile_note'] = notes[-1] if notes else 'no manifest result in the log'

    def gen(self):
        e = self.env()
        rust = self.own_rust()
        if not WIN and not os.environ.get('C2RS_OBJDUMP'):
            od = os.path.join(rust, 'lib', 'rustlib', HOST, 'bin', 'llvm-objdump') if rust else \
                os.path.join(e['RUSTUP_HOME'], 'toolchains', self.toolchain, 'lib', 'rustlib', HOST, 'bin', 'llvm-objdump')
            if not rust or os.path.isfile(od):   # own Rust without llvm-tools: gen_game.py picks the system objdump
                os.environ['C2RS_OBJDUMP'] = od
        r = self.run([sys.executable, 'tools/gen_game.py', '--exe', self.exe, '--jobs', str(self.a.jobs)], 'gen', PORT4, ok=(3, 5))
        last = [l for l in open(os.path.join(self.logs, 'gen.log'), encoding='utf-8', errors='replace').read().split('\n') if l.strip()][-1]
        if r in (3, 5):
            raise DecompileDiffers('generated sources: %s' % last)
        if not last.startswith('generated sources match the reference: build '):
            raise Fail('generated sources: %s' % last)
        self.build_id = last.split()[-1]
        self.state['build_id'] = self.build_id

    def cargo(self):
        if self.sdl:   # the folder the linker finds SDL3 in, under both of its names
            d = os.path.join(self.cache, 'sdl')
            rmtree_rw(d, ignore_errors=True)
            os.makedirs(d)
            for n in (SDL_LIB, 'libSDL3.so'):
                shutil.copyfile(self.sdl, os.path.join(d, n))
        rust = self.own_rust()
        cargo = os.path.join(rust or os.path.join(self.cache, 'cargo'), 'bin', 'cargo' + EXT)
        feat = cargo_flags()
        tc = [] if rust else ['+' + self.toolchain]
        # fetch first (download errors surface here); the build stays --locked but not --offline: an offline Windows
        # build with the sdl3 source feature did not find the `cc` crate in the index cache (N150 c-test 6)
        self.run([cargo] + tc + ['fetch', '--locked'], 'cargo', PORT4)
        self.run([cargo] + tc + ['build', '--release', '--locked', '--bins'] + feat, 'cargo', PORT4)
        self.run([cargo] + tc + ['build', '--release', '--locked', '-p', 'render', '--example', 'rplay'] + feat,
                 'cargo', PORT4)

    def install(self):
        rel = os.path.join(self.target_dir(), 'release')
        for src, name in ((os.path.join(rel, 'examples', 'rplay' + EXT), 'renowhere-game' + EXT),
                          (os.path.join(rel, 'renowhere-texdump' + EXT), 'renowhere-texdump' + EXT),
                          (os.path.join(rel, 'renowhere-upscale' + EXT), 'renowhere-upscale' + EXT)):
            dst = os.path.join(self.out, name)
            shutil.copy2(src, dst + '.new')
            os.replace(dst + '.new', dst)
        if self.sdl:   # beside the game (its rpath): the AppImage's own copy is gone when the game starts without it
            os.makedirs(os.path.join(self.out, 'lib'), exist_ok=True)
            dst = os.path.join(self.out, 'lib', SDL_LIB)
            shutil.copyfile(self.sdl, dst + '.new')
            os.replace(dst + '.new', dst)
        # the source this game was built from (the package's tree manifest): the launcher rebuilds when its source differs
        tree = os.path.join(PORT4, 'tree.sha256')
        open(os.path.join(self.out, 'source-id.txt'), 'w', newline='\n', encoding='utf-8').write((sha_file(tree) if os.path.isfile(tree) else '') + '\n')
        open(os.path.join(self.out, 'build-id.txt'), 'w', newline='\n', encoding='utf-8').write(self.build_id + '\n')   # last: the install is complete

    def cleanup(self):
        if self.a.delete_cache:   # cache folders only: the player's own tools are never touched
            for d in ('tools', 'downloads', 'rustup', 'cargo', 'target', 'sdl', 'zig-cache'):
                rmtree_rw(os.path.join(self.cache, d), ignore_errors=True)
            rmtree_rw(self.target_dir(), ignore_errors=True)
            self.state = {'build_id': self.build_id}
            self.save()

    def main(self):
        only = set(self.a.only or [])
        on = lambda n: not only or n in only
        tool_shas = sorted(t['sha256'] for t in self.tools.values())
        self.staged('preflight', None, self.preflight)
        k_tools = key_of('tools', tool_shas)
        k_dec_tools = k_tools
        if self.own:
            # own tools: the keys follow what is downloaded and which own tool (folder, version) is used; without own
            # tools the keys stay those of 0.2.4 (no rebuild after an update)
            k_tools = key_of('tools', sorted(t['sha256'] for t in self.fetched().values()),
                             sorted((n, r.root, r.version) for n, r in self.own.items()))
            k_dec_tools = key_of('decompile-tools', self.tool_id('ghidra'), self.tool_id('java'))
        if on('fetch'): self.staged('fetch', k_tools, self.fetch)
        if on('unpack'): self.staged('unpack', k_tools, self.unpack)
        k_rust = key_of('rust', self.toolchain, k_tools)
        if self.own_rust():
            k_rust = key_of('rust', self.tool_id('rust'))
            if on('rust'): say('STAGE', 'rust', 'skip')
        elif on('rust'): self.staged('rust', k_rust, self.rustup)
        gh = os.path.join(PORT4, 'tools', 'ghidra')
        scripts = sorted((f, sha_file(os.path.join(gh, f))) for f in os.listdir(gh) if f.endswith(('.java', '.txt', '.tsv')))
        manifest = self.manifest()
        if on('decompile') and on('gen') and gen_matches(manifest):
            # the generated sources on disk already are this version's (an update that does not change them, decided
            # 2026-12-01): no decompile, no generation
            say('STAGE', 'decompile', 'skip')
            say('STAGE', 'gen', 'skip')
            self.build_id = hashlib.sha256(open(manifest, 'rb').read()).hexdigest()[:16]
            self.state['build_id'] = self.build_id
            self.save()
        else:
            k_dec = key_of('decompile', self.exe_sha, k_dec_tools, scripts, sha_file(os.path.join(PORT4, 'tools', 'decompile_game.py')))
            have_dec = lambda: all(os.path.isdir(os.path.join(self.decomp(), d)) for d in ('dec2', 'dec2n'))
            if on('decompile'): self.staged('decompile', k_dec, self.decompile, have_dec)
            k_gen = key_of('gen', k_dec, sha_file(manifest))
            have_gen = lambda: os.path.isfile(os.path.join(PORT4, 'render', 'src', 'gen_render.rs'))
            if on('gen'):
                # the generated sources are the check (the edition's gen manifest): Ghidra's analysis can vary between
                # runs and machines, gen absorbs the known variants, anything else differs there. A decompile whose
                # generation does not match is dropped and made again from scratch, up to 3 attempts (hotfix 0.2.4)
                tried = []
                for attempt in range(1, 4):
                    try:
                        self.staged('gen', k_gen, self.gen, have_gen)
                        break
                    except DecompileDiffers as e:   # a failure the decompile did not cause stops at once (no retry)
                        tried.append('attempt %d: %s; decompile manifest: %s'
                                     % (attempt, e, self.state.get('decompile_note', 'not recorded (decompile from an earlier start)')))
                        say('PROGRESS gen %d 3 %s' % (attempt, tried[-1]))
                        self.drop_decompile()
                        if not on('decompile') or attempt == 3:
                            raise Fail('the generated sources differ from the release in %d attempts; please report it '
                                       '(logs: %s)\n%s' % (attempt, self.logs, '\n'.join(tried)))
                        self.staged('decompile', k_dec, self.decompile, have_dec)
        # cargo follows what it compiles: the generated sources (their manifest) and the port's own sources; cargo itself
        # then recompiles only the crates whose files changed (the source sync keeps unchanged files' times)
        k_cargo = key_of('cargo', sha_file(manifest), k_rust, sha_file(os.path.join(PORT4, 'Cargo.lock')), ' '.join(cargo_flags()), source_key(), *self.link_id())
        rplay = os.path.join(self.target_dir(), 'release', 'examples', 'rplay' + EXT)
        if on('cargo'): self.staged('cargo', k_cargo, self.cargo, lambda: os.path.isfile(rplay))
        if on('install'): self.staged('install', None, self.install)
        if self.state.pop('decompile_slow', None):   # done: a later build starts with the short limit again
            self.save()
        self.staged('cleanup', None, self.cleanup)
        say('BUILD', self.build_id)


def main():
    # the launcher reads this output as UTF-8 (review B5: a piped Windows stdout is the ANSI code page)
    for s in (sys.stdout, sys.stderr):
        try:
            s.reconfigure(encoding='utf-8', errors='replace')
        except (AttributeError, ValueError):
            pass
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--exe')
    ap.add_argument('--cache')
    ap.add_argument('--out')
    ap.add_argument('--delete-cache', action='store_true')
    ap.add_argument('--jobs', type=int, default=os.cpu_count() or 1)
    ap.add_argument('--only', nargs='*')
    ap.add_argument('--tool', action='append', metavar='NAME=DIR', help='use your own tool folder instead of the pinned download')
    ap.add_argument('--sdl', metavar='FILE', help="Linux: the package's own libSDL3.so.0; the game is then linked by the pinned Zig")
    ap.add_argument('--check-tools', action='store_true', help='check the --tool folders (TOOL lines) and exit')
    a = ap.parse_args()
    if a.check_tools:   # the launcher's "Test" button: no build, nothing written
        try:
            own = own_tools.parse(a.tool, os.environ, OS)
        except ValueError as e:
            say('ERROR', e)
            sys.exit(1)
        for r in own_tools.check_all(own, pins(json.load(open(os.path.join(PORT4, 'tools', 'build_tools.json')))), OS):
            say(r.line())
        return
    if not (a.exe and a.cache and a.out):
        ap.error('--exe, --cache and --out are required')
    try:
        Build(a).main()
    except Fail as e:
        say('ERROR', e)
        sys.exit(1)
    except Exception as e:   # anything else: the launcher shows the ERROR line; the traceback goes to the log folder (review B3)
        import traceback
        log = os.path.join(a.cache, 'logs', 'driver-error.log')
        try:
            os.makedirs(os.path.dirname(log), exist_ok=True)
            with open(log, 'w', newline='\n', encoding='utf-8') as f:
                traceback.print_exc(file=f)
        except OSError:
            log = '(could not be written)'
        say('ERROR', '%s: %s (details: %s)' % (type(e).__name__, e, log))
        sys.exit(1)


if __name__ == '__main__':
    main()
