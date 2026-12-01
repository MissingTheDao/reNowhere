#!/usr/bin/env python3
"""build_game.py (option C): builds the game on the player's machine from the shipped source tree (port4) and the
player's own bugs.exe: fetch the pinned tools (tools/build_tools.json, official sources, sha256 checked) into CACHE,
unpack, install the pinned Rust toolchain inside CACHE, decompile (tools/decompile_game.py), generate (tools/gen_game.py),
cargo build, install the binaries into OUTDIR. Nothing outside CACHE / OUTDIR is changed (no PATH, no registry).
Usage: build_game.py --exe EXE --cache CACHE --out OUTDIR [--delete-cache] [--jobs N] [--only STAGE ...]
Protocol on stdout: `STAGE <name> start|done|skip`, `PROGRESS <name> <done> <total> <text>`, `ERROR <text>` (exit 1),
`BUILD <build id>` (exit 0). Child output: CACHE/logs/<stage>.log.
Drafted by the local model from a spec (stage list, protocol, keys); rewritten in review (tool names / roots, keys
chained to their inputs, env carried between stages, exec bits, logs appended, build id kept on skip)."""
import argparse, hashlib, json, os, shutil, subprocess, sys, tarfile, time, zipfile

PORT4 = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WIN = os.name == 'nt'
OS = 'windows' if WIN else 'linux'
EXT = '.exe' if WIN else ''
HOST = 'x86_64-pc-windows-gnullvm' if WIN else 'x86_64-unknown-linux-gnu'


def say(*a):
    print(*a, flush=True)


def cargo_flags():
    """the game build's cargo flags; part of the cargo stage key, so a change rebuilds (2026-11-30: a flag change was
    skipped and the old binaries installed). sim/release: the diagnostic env switches compiled out; stripped binaries
    (release plan: debug env hooks off, binaries stripped)."""
    return ['--features', 'sim/release' + (',sdl3-sys/build-from-source-static' if WIN else ''),
            '--config', 'profile.release.strip=true']


class Fail(Exception):
    pass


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


def key_of(*parts):
    return hashlib.sha256(json.dumps(parts, sort_keys=True).encode()).hexdigest()


class Build:
    def __init__(self, a):
        self.a = a
        self.cache = os.path.abspath(a.cache)
        self.out = os.path.abspath(a.out)
        self.exe = os.path.abspath(a.exe)
        self.logs = os.path.join(self.cache, 'logs')
        os.makedirs(self.logs, exist_ok=True)
        os.makedirs(self.out, exist_ok=True)
        cfg = json.load(open(os.path.join(PORT4, 'tools', 'build_tools.json')))
        self.rust = cfg['rust_toolchain']
        self.tools = {n: t for n, t in cfg['tools'].items() if OS in t['os']}
        self.toolchain = '%s-%s' % (self.rust, HOST)
        self.state_path = os.path.join(self.cache, 'state.json')
        try:
            self.state = json.load(open(self.state_path))
        except (OSError, ValueError):
            self.state = {}
        self.exe_sha = None
        self.build_id = self.state.get('build_id')

    # helpers
    def save(self):
        json.dump(self.state, open(self.state_path + '.new', 'w'))
        os.replace(self.state_path + '.new', self.state_path)

    def root(self, name):
        d = os.path.join(self.cache, 'tools', name)
        e = os.listdir(d)
        return os.path.join(d, e[0]) if len(e) == 1 and os.path.isdir(os.path.join(d, e[0])) else d

    def target_dir(self):
        """cargo's target dir. The sdl3 build script's link path breaks at a space (N150 c-test 6: "C:\\cold cache"), and
        an 8.3 short form did not survive cargo; so on Windows a cache path with a space uses %SystemDrive%\\renowhere-target."""
        t = os.path.join(self.cache, 'target')
        if not WIN or ' ' not in t:
            return t
        return os.path.join(os.environ.get('SystemDrive', 'C:') + os.sep, 'renowhere-target')

    def env(self):
        e = dict(os.environ)
        e['RUSTUP_HOME'] = os.path.join(self.cache, 'rustup')
        e['CARGO_HOME'] = os.path.join(self.cache, 'cargo')
        e['CARGO_TARGET_DIR'] = self.target_dir()
        e['RENOWHERE_DECOMP'] = self.decomp()   # tools/gen_game.py reads the decompile there
        e.pop('RUSTUP_TOOLCHAIN', None)
        paths = [os.path.join(e['CARGO_HOME'], 'bin')]
        if WIN:
            for n in ('llvm-mingw', 'cmake-windows'):
                if os.path.isdir(os.path.join(self.cache, 'tools', n)):
                    paths.append(os.path.join(self.root(n), 'bin'))
        e['PATH'] = os.pathsep.join(paths + [e.get('PATH', '')])
        jdk = 'jdk-windows' if WIN else 'jdk-linux'
        if os.path.isdir(os.path.join(self.cache, 'tools', jdk)):
            e['JAVA_HOME'] = self.root(jdk)
        return e

    def run(self, cmd, stage, cwd=None, ok=()):
        log = os.path.join(self.logs, stage + '.log')
        with open(log, 'a', encoding='utf-8', errors='replace') as f:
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
        open(os.path.join(self.logs, name + '.log'), 'w').close()
        t0 = time.time()
        fn()
        if key is not None:
            self.state[name] = key
            self.save()
        say('STAGE', name, 'done', '%.0fs' % (time.time() - t0))

    # stages
    def preflight(self):
        free = shutil.disk_usage(self.cache).free
        if free < 5 << 30:
            raise Fail('not enough free disk space in %s: %.1f GiB, 5 GiB needed' % (self.cache, free / (1 << 30)))
        if not os.path.isfile(self.exe):
            raise Fail('bugs.exe not found: %s' % self.exe)
        self.exe_sha = sha_file(self.exe)
        want = open(os.path.join(PORT4, 'tools', 'ghidra', 'bugs.exe.sha256')).read().strip()[:64]
        if self.exe_sha != want:
            raise Fail('unsupported bugs.exe (sha256 %s); this build needs the US v1.6 executable' % self.exe_sha)
        tree = os.path.join(PORT4, 'tree.sha256')
        if os.path.isfile(tree):   # the shipped tree (export_public.py); a developer tree has none
            bad = [rel for h, rel in (l.split('  ', 1) for l in open(tree, encoding='utf-8').read().split('\n') if l)
                   if not os.path.isfile(os.path.join(PORT4, rel)) or sha_file(os.path.join(PORT4, rel)) != h]
            if bad:
                raise Fail('the source files are damaged or changed (%d files, first: %s); reinstall reNowhere' % (len(bad), bad[0]))
        need = ['curl'] if WIN else ['cc', 'curl', 'tar', 'cmake', 'pkg-config']
        missing = [p for p in need if not shutil.which(p)]
        if missing:
            raise Fail('missing programs: %s; install them with your package manager' % ', '.join(missing))

    def fetch(self):
        dl = os.path.join(self.cache, 'downloads')
        os.makedirs(dl, exist_ok=True)
        for name, t in self.tools.items():
            target = os.path.join(dl, os.path.basename(t['url']))
            if os.path.exists(target) and sha_file(target) == t['sha256']:
                continue
            part = target + '.part'
            p = subprocess.Popen(['curl', '-L', '--fail', '--retry', '3', '-C', '-', '-s', '-S', '-o', part, t['url']],
                                 stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            while p.poll() is None:
                say('PROGRESS fetch %d %d %s' % (os.path.getsize(part) if os.path.exists(part) else 0, t.get('size', 0), name))
                time.sleep(1)
            if p.returncode:
                raise Fail('%s: download failed (curl exit %d: %s)' % (name, p.returncode, p.stderr.read().decode(errors='replace').strip()[:200]))
            if sha_file(part) != t['sha256']:
                os.remove(part)
                raise Fail('%s: checksum mismatch' % name)
            os.replace(part, target)

    def unpack(self):
        for i, (name, t) in enumerate(self.tools.items()):
            say('PROGRESS unpack %d %d %s' % (i, len(self.tools), name))
            src = os.path.join(self.cache, 'downloads', os.path.basename(t['url']))
            dest = os.path.join(self.cache, 'tools', name)
            shutil.rmtree(dest, ignore_errors=True)
            os.makedirs(dest)
            if t['unpack'] == 'zip':
                with zipfile.ZipFile(src) as z:
                    for m in z.infolist():
                        if os.path.isabs(m.filename) or '..' in m.filename.replace('\\', '/').split('/'):
                            raise Fail('%s: unsafe path in the archive: %s' % (name, m.filename))
                        z.extract(m, dest)
                        mode = (m.external_attr >> 16) & 0o777
                        if mode & 0o111 and not WIN:
                            os.chmod(os.path.join(dest, m.filename), mode)
            elif t['unpack'] == 'tar.gz':
                with tarfile.open(src) as tf:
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
        shutil.rmtree(self.decomp(), ignore_errors=True)

    def decompile(self):
        """one fresh decompile. Its manifest result (tools/ghidra/decomp.sha256, a diagnostic) is kept for the error
        report; whether the decompile is usable is decided by the generated sources (gen, hotfix 0.2.4)"""
        shutil.rmtree(self.decomp(), ignore_errors=True)
        self.run([sys.executable, 'tools/decompile_game.py', '--ghidra', self.root('ghidra'), '--exe', self.exe,
                  '--work', self.decomp()], 'decompile', PORT4)
        notes = [l.strip() for l in open(os.path.join(self.logs, 'decompile.log'), encoding='utf-8', errors='replace')
                 if l.startswith(('decompile differs from the reference', 'decompile matches the reference'))]
        self.state['decompile_note'] = notes[-1] if notes else 'no manifest result in the log'

    def gen(self):
        e = self.env()
        if not WIN and not os.environ.get('C2RS_OBJDUMP'):
            os.environ['C2RS_OBJDUMP'] = os.path.join(e['RUSTUP_HOME'], 'toolchains', self.toolchain, 'lib', 'rustlib',
                                                      HOST, 'bin', 'llvm-objdump')
        self.run([sys.executable, 'tools/gen_game.py', '--exe', self.exe, '--jobs', str(self.a.jobs)], 'gen', PORT4)
        last = [l for l in open(os.path.join(self.logs, 'gen.log'), encoding='utf-8', errors='replace').read().split('\n') if l.strip()][-1]
        if not last.startswith('generated sources match the reference: build '):
            raise Fail('generated sources: %s' % last)
        self.build_id = last.split()[-1]
        self.state['build_id'] = self.build_id

    def cargo(self):
        cargo = os.path.join(self.cache, 'cargo', 'bin', 'cargo' + EXT)
        feat = cargo_flags()
        tc = '+' + self.toolchain
        # fetch first (download errors surface here); the build stays --locked but not --offline: an offline Windows
        # build with the sdl3 source feature did not find the `cc` crate in the index cache (N150 c-test 6)
        self.run([cargo, tc, 'fetch', '--locked'], 'cargo', PORT4)
        self.run([cargo, tc, 'build', '--release', '--locked', '--bins'] + feat, 'cargo', PORT4)
        self.run([cargo, tc, 'build', '--release', '--locked', '-p', 'render', '--example', 'rplay'] + feat,
                 'cargo', PORT4)

    def install(self):
        rel = os.path.join(self.target_dir(), 'release')
        for src, name in ((os.path.join(rel, 'examples', 'rplay' + EXT), 'renowhere-game' + EXT),
                          (os.path.join(rel, 'renowhere-texdump' + EXT), 'renowhere-texdump' + EXT),
                          (os.path.join(rel, 'renowhere-upscale' + EXT), 'renowhere-upscale' + EXT)):
            dst = os.path.join(self.out, name)
            shutil.copy2(src, dst + '.new')
            os.replace(dst + '.new', dst)
        # the source this game was built from (the package's tree manifest): the launcher rebuilds when its source differs
        tree = os.path.join(PORT4, 'tree.sha256')
        open(os.path.join(self.out, 'source-id.txt'), 'w').write((sha_file(tree) if os.path.isfile(tree) else '') + '\n')
        open(os.path.join(self.out, 'build-id.txt'), 'w').write(self.build_id + '\n')   # last: the install is complete

    def cleanup(self):
        if self.a.delete_cache:
            for d in ('tools', 'downloads', 'rustup', 'cargo', 'target'):
                shutil.rmtree(os.path.join(self.cache, d), ignore_errors=True)
            shutil.rmtree(self.target_dir(), ignore_errors=True)
            self.state = {'build_id': self.build_id}
            self.save()

    def main(self):
        only = set(self.a.only or [])
        on = lambda n: not only or n in only
        tool_shas = sorted(t['sha256'] for t in self.tools.values())
        self.staged('preflight', None, self.preflight)
        k_tools = key_of('tools', tool_shas)
        if on('fetch'): self.staged('fetch', k_tools, self.fetch)
        if on('unpack'): self.staged('unpack', k_tools, self.unpack)
        k_rust = key_of('rust', self.toolchain, k_tools)
        if on('rust'): self.staged('rust', k_rust, self.rustup)
        gh = os.path.join(PORT4, 'tools', 'ghidra')
        scripts = sorted((f, sha_file(os.path.join(gh, f))) for f in os.listdir(gh) if f.endswith(('.java', '.txt', '.tsv')))
        k_dec = key_of('decompile', self.exe_sha, k_tools, scripts, sha_file(os.path.join(PORT4, 'tools', 'decompile_game.py')))
        have_dec = lambda: all(os.path.isdir(os.path.join(self.decomp(), d)) for d in ('dec2', 'dec2n'))
        if on('decompile'): self.staged('decompile', k_dec, self.decompile, have_dec)
        k_gen = key_of('gen', k_dec, sha_file(os.path.join(gh, 'gen.sha256')))
        have_gen = lambda: os.path.isfile(os.path.join(PORT4, 'render', 'src', 'gen_render.rs'))
        if on('gen'):
            # the generated sources are the check (tools/ghidra/gen.sha256): Ghidra's analysis can vary between runs and
            # machines, gen absorbs the known variants, anything else differs there. A decompile whose generation does
            # not match is dropped and made again from scratch, up to 3 attempts (hotfix 0.2.4)
            tried = []
            for attempt in range(1, 4):
                try:
                    self.staged('gen', k_gen, self.gen, have_gen)
                    break
                except Fail as e:
                    tried.append('attempt %d: %s; decompile manifest: %s'
                                 % (attempt, e, self.state.get('decompile_note', 'not recorded (decompile from an earlier start)')))
                    say('PROGRESS gen %d 3 %s' % (attempt, tried[-1]))
                    self.drop_decompile()
                    if not on('decompile') or attempt == 3:
                        raise Fail('the generated sources differ from the release in %d attempts; please report it '
                                   '(logs: %s)\n%s' % (attempt, self.logs, '\n'.join(tried)))
                    self.staged('decompile', k_dec, self.decompile, have_dec)
        k_cargo = key_of('cargo', k_gen, k_rust, sha_file(os.path.join(PORT4, 'Cargo.lock')), ' '.join(cargo_flags()), source_key())
        rplay = os.path.join(self.target_dir(), 'release', 'examples', 'rplay' + EXT)
        if on('cargo'): self.staged('cargo', k_cargo, self.cargo, lambda: os.path.isfile(rplay))
        if on('install'): self.staged('install', None, self.install)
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
    ap.add_argument('--exe', required=True)
    ap.add_argument('--cache', required=True)
    ap.add_argument('--out', required=True)
    ap.add_argument('--delete-cache', action='store_true')
    ap.add_argument('--jobs', type=int, default=os.cpu_count() or 1)
    ap.add_argument('--only', nargs='*')
    a = ap.parse_args()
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
            with open(log, 'w', encoding='utf-8') as f:
                traceback.print_exc(file=f)
        except OSError:
            log = '(could not be written)'
        say('ERROR', '%s: %s (details: %s)' % (type(e).__name__, e, log))
        sys.exit(1)


if __name__ == '__main__':
    main()
