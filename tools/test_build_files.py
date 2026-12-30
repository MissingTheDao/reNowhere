#!/usr/bin/env python3
"""Tests for the build tools' file handling (2026-12-02, N150 rc1: WinError 5 deleting a read-only bugs.exe copy):
rmtree_rw deletes a tree with read-only files and folders (POSIX refuses through the folder, Windows through the file),
and the decompile's copy of the game exe does not keep a read-only mode. Run: python3 tools/test_build_files.py"""
import time
import contextlib, io, os, re, shutil, stat, sys, tempfile, unittest, unittest.mock
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_game, decompile_game


def readonly_tree(root):
    d = os.path.join(root, 'proj', 'sub')
    os.makedirs(d)
    for n in ('bugs.exe', 'x.gpr'):
        with open(os.path.join(d, n), 'wb') as f: f.write(b'x')
        os.chmod(os.path.join(d, n), stat.S_IREAD)
    os.chmod(d, stat.S_IREAD | stat.S_IEXEC)
    return os.path.join(root, 'proj')


class T(unittest.TestCase):
    def test_release_tar_has_no_user_names(self):
        # QA X6: the package's tar entries carry no uid/gid or user/group names
        import package, tarfile
        src = os.path.join(self.t, 'pkg'); os.makedirs(src)
        with open(os.path.join(src, 'a.txt'), 'w', newline='\n', encoding='utf-8') as f: f.write('x')
        out = os.path.join(self.t, 'p.tar.gz')
        with tarfile.open(out, 'w:gz') as tar: tar.add(src, arcname='pkg', filter=package.anonymous)
        with tarfile.open(out) as tar:
            for m in tar.getmembers(): self.assertEqual((m.uid, m.gid, m.uname, m.gname), (0, 0, '', ''), m.name)

    def test_release_binary_path_check(self):
        # QA S2: package.py refuses a launcher binary with the builder's home paths
        import package
        self.assertEqual(package.local_paths(b'x/home/alice/.cargo/registry/a.rs y'), ['/home/alice/'])
        self.assertEqual(package.local_paths(b'C:\\Users\\bob\\.cargo\\x C:/users/Ann/y'), ['C:/users/Ann/', 'C:\\Users\\bob\\'])
        self.assertEqual(package.local_paths(b'cargo/registry/src/a.rs /rustc/0123/library C:\\Windows\\System32'), [])

    @unittest.skipUnless(shutil.which('curl'), 'no curl')
    def test_downloads_refuse_plain_http(self):
        # QA S4: curl with the download flags refuses an http URL (exit 1: unsupported protocol) before any connection
        import subprocess
        r = subprocess.run(['curl', '-L', *build_game.CURL_HTTPS, '-s', '-o', os.devnull, 'http://127.0.0.1:9/x'])
        self.assertEqual(r.returncode, 1)

    def ghidra(self, body, *args):
        """decompile_game.run_with_log on a stand-in for Ghidra, with short waits; returns the seconds it took"""
        import time
        t0 = time.time()
        with unittest.mock.patch.object(decompile_game, 'STALL_SECONDS', 6), unittest.mock.patch.object(decompile_game, 'EXIT_SECONDS', 1, create=True), \
                unittest.mock.patch.object(decompile_game, 'POLL_SECONDS', 0.2, create=True), contextlib.redirect_stdout(io.StringIO()):
            decompile_game.run_with_log([sys.executable, '-u', '-c', 'import sys, time\n' + body, *(args or ['-readOnly'])], os.path.join(self.t, 'ghidra_t.log'))
        return time.time() - t0

    DONE = 'print("INFO  REPORT: Discarding changes to the following read-only file: /bugs.exe (HeadlessAnalyzer)  ")\n'

    def test_ghidra_that_reported_its_end_but_never_exits(self):
        # RC step 9 (stock Wine, 2026-12-22): Java's window toolkit hangs in its shutdown now and then after the finished run
        for last, args in ((self.DONE, ()), ('print("INFO  NanDecomp.java> NanDecomp done (GhidraScript)  ")\n', ()),
                           ('print("INFO  REPORT: Import succeeded (HeadlessAnalyzer)  ")\n', ('-import',))):
            self.assertLess(self.ghidra(last + 'print("OpenJDK 64-Bit Server VM warning: x")\ntime.sleep(60)', *args), 5.5)

    def test_ghidra_that_hangs_before_its_end_still_fails(self):
        for body, args in (('print("INFO  REPORT: Save succeeded for: /bugs.exe (HeadlessAnalyzer)")\n', ('-import',)),
                           ('print("INFO  DecompAll.java> DecompAll done (GhidraScript)  ")\n', ('-import',)),   # the project is not saved yet
                           ('print("INFO  REPORT: Execute script: RenderDecomp.java (HeadlessAnalyzer)")\n', ()),
                           (self.DONE + 'print("ERROR later")\n', ())):
            with self.assertRaises(SystemExit): self.ghidra(body + 'time.sleep(60)', *args)

    def test_ghidra_exit_code_still_counts(self):
        self.ghidra(self.DONE)
        with self.assertRaises(SystemExit): self.ghidra(self.DONE + 'sys.exit(1)')

    def test_a_function_the_decompiler_gave_up_on_is_not_a_finished_run(self):
        # review 2026-12-23: "// failed" went into the output, the stage counted as done and every Retry failed on it
        with self.assertRaises(SystemExit) as e:
            self.ghidra('print("INFO  DecompAll.java> INCOMPLETE 00401000 time limit (GhidraScript)  ")\n' + self.DONE)
        self.assertEqual(e.exception.code, 6)
        self.assertEqual(decompile_game.incomplete(os.path.join(self.t, 'ghidra_t.log')), ['00401000 time limit'])

    SLOW = 'print("INFO  DecompAll.java> INCOMPLETE 00401000 time limit (GhidraScript)  ")\n'

    def test_the_first_time_limit_ends_the_run(self):
        # review 2026-12-23: a decompiler that hangs on every function would have run through all of them, 120 s each
        import time
        mark = os.path.join(self.t, 'next-function')
        t0 = time.time()
        with self.assertRaises(SystemExit) as e:
            self.ghidra(self.SLOW + 'time.sleep(12)\n__import__("os").mkdir(%r)\n' % mark + self.DONE)
        self.assertEqual(e.exception.code, 6)
        self.assertLess(time.time() - t0, 8)
        self.assertFalse(os.path.exists(mark))

    def test_only_a_whole_time_limit_line_ends_the_run(self):
        half = 'sys.stdout.write("INFO  DecompAll.java> INCOMPLETE 00401000 time li"); sys.stdout.flush(); time.sleep(3)\n'
        with self.assertRaises(SystemExit) as e: self.ghidra(half + 'print("mit (GhidraScript)  ")\n' + self.DONE)
        self.assertEqual(e.exception.code, 6)
        mark = os.path.join(self.t, 'ran-on')   # an error lets the run go on to its end, as before
        with self.assertRaises(SystemExit) as e:
            self.ghidra(self.SLOW.replace('time limit', 'error') + 'time.sleep(2)\n__import__("os").mkdir(%r)\n' % mark + self.DONE)
        self.assertEqual((e.exception.code, os.path.exists(mark)), (1, True))

    def test_a_clean_run_is_not_stopped(self):
        mark = os.path.join(self.t, 'to-the-end')
        self.ghidra('print("INFO  DecompAll.java> at 00401000 (GhidraScript)  ")\ntime.sleep(3)\n__import__("os").mkdir(%r)\n' % mark + self.DONE)
        self.assertTrue(os.path.exists(mark))

    def test_a_decompiler_error_is_not_answered_with_more_time(self):
        for why in ('error', 'exception'):
            with self.assertRaises(SystemExit) as e:
                self.ghidra('print("INFO  DecompAll.java> INCOMPLETE 00401000 %s (GhidraScript)  ")\n' % why + self.DONE)
            self.assertEqual(e.exception.code, 1)

    def test_every_script_reports_a_function_it_gave_up_on(self):
        gh = os.path.join(os.path.dirname(os.path.abspath(build_game.__file__)), 'ghidra')
        n = 0
        for f in os.listdir(gh):
            if not f.endswith('.java'): continue
            with open(os.path.join(gh, f), encoding='utf-8') as h: t = h.read()
            calls = t.count('.decompileFunction(')
            n += calls
            if calls:
                self.assertIn('INCOMPLETE', t, f)
                self.assertIn('RENOWHERE_DECOMPILE_SECONDS', t, f)
                # every decompile first says where it is: a quiet log would end a slow PC's run before its time limit
                self.assertEqual(len(re.findall(r'\bat\([^;]*\); DecompileResults \w+ ?= ?\w+\.decompileFunction\(', t)), calls, f)
        self.assertGreaterEqual(n, 6)

    def test_decompile_tries_again_with_more_time(self):
        def build(state, answers):
            b = build_game.Build.__new__(build_game.Build)
            b.state, b.logs, b.exe, b.cache, seen = state, self.t, 'x', self.t, []
            open(os.path.join(self.t, 'decompile.log'), 'w', newline='\n', encoding='utf-8').close()
            b.save, b.root, b.decomp = lambda: None, lambda n: n, lambda: os.path.join(self.t, 'decomp')
            def run(cmd, stage, cwd=None, ok=()):
                seen.append(int(cmd[cmd.index('--limit') + 1])); self.assertIn(6, ok); return answers.pop(0)
            b.run = run
            return b, seen
        with contextlib.redirect_stdout(io.StringIO()):
            b, seen = build({}, [0]); b.decompile(); self.assertEqual((seen, 'decompile_slow' in b.state), ([120], False))
            b, seen = build({}, [6, 0]); b.decompile(); self.assertEqual(seen, [120, 600])
            b, seen = build({}, [6, 6])
            with self.assertRaises(build_game.Fail): b.decompile()
            self.assertEqual(seen, [120, 600]); self.assertNotIn('decompile_note', b.state)
            b, seen = build(b.state, [0]); b.decompile(); self.assertEqual(seen, [1800])   # the player's Retry
            b, seen = build({'decompile_slow': True}, [6])
            with self.assertRaises(build_game.Fail) as e: b.decompile()
            self.assertIn('longest limit', str(e.exception))

    def test_a_run_that_cannot_be_stopped_ends_with_an_error(self):
        # taskkill failing: the wait after it had no limit
        import subprocess, time
        kill, left = subprocess.Popen.kill, []
        try:
            with unittest.mock.patch.object(decompile_game, 'kill_tree', left.append), unittest.mock.patch.object(subprocess.Popen, 'kill', lambda p: None), \
                    unittest.mock.patch.object(decompile_game, 'STOP_SECONDS', 0.5, create=True):
                for body in (self.DONE, 'print("INFO  working")\n'):
                    t0 = time.time()
                    with self.assertRaises(SystemExit): self.ghidra(body + 'time.sleep(25)')
                    self.assertLess(time.time() - t0, 15)
        finally:
            for p in left: kill(p); p.wait()

    def windows_fetch(self, fetcher, sha=None, curl=False):
        """Build.fetch as on Windows with one pinned tool: `fetcher` = the body of a stand-in for the launcher's
        `--download <url> <file>`; PATH holds no program at all, or only a curl that leaves a mark when it is started"""
        import hashlib
        data = b'tool bytes'
        b = build_game.Build.__new__(build_game.Build)
        b.cache, b.own = self.t, {}
        b.tools = {'ghidra': {'url': 'https://example.invalid/g.zip', 'sha256': sha or hashlib.sha256(data).hexdigest(), 'size': len(data)}}
        exe, path = os.path.join(self.t, 'fake launcher'), os.path.join(self.t, 'path')
        os.makedirs(path)
        for f, body in [(exe, fetcher)] + ([(os.path.join(path, 'curl'), 'open(%r, "wb").close(); sys.exit(1)' % os.path.join(self.t, 'curl-ran'))] if curl else []):
            with open(f, 'w', newline='\n', encoding='utf-8') as h: h.write('#!%s\nimport os, sys\n%s\n' % (sys.executable, body))
            os.chmod(f, 0o755)
        with unittest.mock.patch.object(build_game, 'WIN', True), unittest.mock.patch.object(build_game.time, 'sleep', lambda s: None), \
                unittest.mock.patch.dict(os.environ, {'PATH': path, 'RENOWHERE_FETCH': exe}), \
                contextlib.redirect_stdout(io.StringIO()):
            b.fetch()
        return os.path.join(self.t, 'downloads', 'g.zip')

    GOOD = 'assert sys.argv[1:3] == ["--download", "https://example.invalid/g.zip"], sys.argv\nopen(sys.argv[3], "wb").write(b"tool bytes")'

    @unittest.skipIf(os.name == 'nt', 'the stand-in is a script with a shebang')
    def test_windows_downloads_need_no_curl(self):
        # RC step 9 (stock Wine, 2026-12-22): "ghidra: no curl to download it" on a system without curl.exe
        with open(self.windows_fetch(self.GOOD), 'rb') as f: self.assertEqual(f.read(), b'tool bytes')

    @unittest.skipIf(os.name == 'nt', 'the stand-in is a script with a shebang')
    def test_windows_downloads_never_start_curl(self):
        # always the launcher's downloader, also where curl exists (Coordinator: else Windows 11 never runs this path)
        self.assertTrue(os.path.isfile(self.windows_fetch(self.GOOD, curl=True)))
        self.assertFalse(os.path.exists(os.path.join(self.t, 'curl-ran')))

    @unittest.skipIf(os.name == 'nt', 'the stand-in is a script with a shebang')
    def test_windows_download_is_retried(self):
        n = os.path.join(self.t, 'tries')
        self.windows_fetch('open(%r, "ab").write(b"x")\nif os.path.getsize(%r) < 3: sys.exit("broke off")\n%s' % (n, n, self.GOOD))
        self.assertEqual(os.path.getsize(n), 3)

    @unittest.skipIf(os.name == 'nt', 'the stand-in is a script with a shebang')
    def test_windows_download_failures_are_reported(self):
        for body, sha, text in [('sys.exit("the server answered HTTP 404")', None, 'HTTP 404'), (self.GOOD, '0' * 64, 'checksum')]:
            self.t = tempfile.mkdtemp(dir=self.t)
            with self.assertRaises(build_game.Fail) as e: self.windows_fetch(body, sha)
            self.assertIn(text, str(e.exception))
            self.assertFalse(os.path.exists(os.path.join(self.t, 'downloads', 'g.zip')))
            self.assertTrue(os.path.isfile(os.path.join(self.t, 'downloads', 'MISSING.txt')))

    @unittest.skipIf(os.name == 'nt', 'the stand-in is a script with a shebang')
    def test_windows_download_goes_on_with_its_part(self):
        # two bytes an attempt, broken every time: more attempts than the three that may bring nothing
        self.windows_fetch('f = open(sys.argv[3], "ab"); n = f.tell(); f.write(b"tool bytes"[n:n+2]); f.close()\nif n < 8: sys.exit("broke off")')
        # a part that belongs to something else: once more from the start
        self.t = tempfile.mkdtemp(dir=self.t)
        os.makedirs(os.path.join(self.t, 'downloads'))
        with open(os.path.join(self.t, 'downloads', 'g.zip.part'), 'wb') as f: f.write(b'oth')
        z = self.windows_fetch('f = open(sys.argv[3], "ab"); f.write(b"tool bytes"[f.tell():]); f.close()')
        with open(z, 'rb') as f: self.assertEqual(f.read(), b'tool bytes')
        self.assertFalse(os.path.exists(os.path.join(self.t, 'downloads', 'MISSING.txt')))
        # complete, but stopped before its check: no download
        self.t = tempfile.mkdtemp(dir=self.t)
        os.makedirs(os.path.join(self.t, 'downloads'))
        with open(os.path.join(self.t, 'downloads', 'g.zip.part'), 'wb') as f: f.write(b'tool bytes')
        self.assertTrue(os.path.isfile(self.windows_fetch('sys.exit("not needed")')))

    @unittest.skipIf(os.name == 'nt', 'the stand-in is a script with a shebang')
    def test_a_file_put_there_by_hand_ends_the_download(self):
        # the download would take a minute; MISSING.txt is there meanwhile, and the player's file (first a wrong one) is taken
        z = os.path.join(self.t, 'downloads', 'g.zip')
        t0 = time.time()
        self.windows_fetch('import time\nd = os.path.dirname(sys.argv[3])\nassert "example.invalid" in open(os.path.join(d, "MISSING.txt")).read()\n'
                           'open(sys.argv[3], "wb").write(b"t")\nopen(%r, "wb").write(b"0123456789"); time.sleep(0.5)\nopen(%r, "wb").write(b"tool bytes"); time.sleep(60)' % (z, z))
        self.assertLess(time.time() - t0, 30)
        with open(z, 'rb') as f: self.assertEqual(f.read(), b'tool bytes')
        self.assertEqual(os.listdir(os.path.dirname(z)), ['g.zip'])

    def test_unpacking_leaves_out_what_the_build_does_not_need(self):
        import zipfile
        b = build_game.Build.__new__(build_game.Build)
        b.cache, b.own = self.t, {}
        b.tools = {'ghidra': {'url': 'https://example.invalid/g.zip', 'unpack': 'zip', 'leave_out': ['Ghidra/Debug/', 'docs/']}}
        os.makedirs(os.path.join(self.t, 'downloads'))
        with zipfile.ZipFile(os.path.join(self.t, 'downloads', 'g.zip'), 'w') as z:
            for n in ('g/Ghidra/Debug/x/long', 'g/Ghidra/Features/a', 'g/docs/b', 'g/support/docs/c'): z.writestr(n, n)
        with contextlib.redirect_stdout(io.StringIO()): b.unpack()
        r = b.root('ghidra')
        self.assertEqual(sorted(os.path.relpath(os.path.join(d, f), r) for d, _, fs in os.walk(r) for f in fs), ['Ghidra/Features/a', 'support/docs/c'])

    def linux_build(self, sdl=True, tool=(), pinned=True):
        """a Build with a stand-in SDL3 and (pinned) an unpacked Zig, in a folder whose name has a space and a quote"""
        import argparse
        cache = os.path.join(self.t, "it's a cache")
        lib = os.path.join(self.t, 'libSDL3.so.0')
        with open(lib, 'wb') as f: f.write(b'sdl')
        b = build_game.Build(argparse.Namespace(cache=cache, out=os.path.join(self.t, 'out'), exe='x', tool=list(tool), sdl=lib if sdl else None))
        z = os.path.join(cache, 'tools', 'zig-linux', 'zig-x')
        if pinned:
            os.makedirs(z)
            with open(os.path.join(z, 'zig'), 'w', newline='\n', encoding='utf-8') as f: f.write('#!/bin/sh\nprintf "%s|" "$@"\n')
            os.chmod(os.path.join(z, 'zig'), 0o755)
        return b

    @unittest.skipIf(os.name == 'nt', 'Linux only')
    def test_linux_links_with_zig_and_the_packages_sdl(self):
        import subprocess
        b = self.linux_build()
        self.assertIn('zig-linux', b.fetched())
        e = b.env()
        out = subprocess.run([e['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER'], '-o', 'a b'], capture_output=True, text=True).stdout
        self.assertEqual(out, 'cc|-target|x86_64-linux-gnu.%s|-o|a b|' % build_game.GLIBC)
        flags = e['CARGO_ENCODED_RUSTFLAGS'].split('\x1f')
        self.assertEqual(flags[-2:], ['-Lnative=' + os.path.join(b.cache, 'sdl'), '-Clink-arg=-Wl,-rpath,$ORIGIN/lib'])
        self.assertTrue(e['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER'].endswith('cc'))   # else rustc talks to it as to ld
        self.assertEqual(e['SDL3_NO_PKG_CONFIG'], '1')
        self.assertEqual(len(b.link_id()), 3)

    @unittest.skipIf(os.name == 'nt', 'Linux only')
    def test_linux_source_build_keeps_the_systems_cc(self):
        b = self.linux_build(sdl=False)
        self.assertNotIn('zig-linux', b.fetched())
        e = b.env()
        for k in ('CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER', 'SDL3_NO_PKG_CONFIG'): self.assertEqual(e.get(k), os.environ.get(k))
        self.assertNotIn('rpath', e['CARGO_ENCODED_RUSTFLAGS'])
        self.assertEqual(b.link_id(), [])

    @unittest.skipIf(os.name == 'nt', 'Linux only')
    def test_linux_own_cc_links_with_the_packages_sdl(self):
        d = os.path.join(self.t, 'mine', 'bin')
        os.makedirs(d)
        with open(os.path.join(d, 'cc'), 'w', newline='\n', encoding='utf-8') as f: f.write('#!/bin/sh\necho "cc (GCC) 14.2.0"\n')
        os.chmod(os.path.join(d, 'cc'), 0o755)
        b = self.linux_build(tool=['linker=' + os.path.dirname(d)], pinned=False)
        with contextlib.redirect_stdout(io.StringIO()) as out: b.check_own()
        self.assertIn('TOOL linker warn 14.2.0', out.getvalue())
        self.assertNotIn('zig-linux', b.fetched())
        e = b.env()
        self.assertEqual(e['CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER'], os.path.join(d, 'cc'))
        self.assertIn('rpath', e['CARGO_ENCODED_RUSTFLAGS'])

    @unittest.skipIf(os.name == 'nt', 'Linux only')
    def test_linux_without_the_zig_download(self):
        # curl fails: with a cc on the system it links the game, without one the build stops and names the missing file
        for cc in (True, False):
            self.t = tempfile.mkdtemp(dir=self.t)
            b = self.linux_build(pinned=False)
            b.tools = {'zig-linux': b.tools['zig-linux']}
            path = os.path.join(self.t, 'path')
            os.makedirs(path)
            for n in ['curl'] + ['cc'] * cc:
                with open(os.path.join(path, n), 'w', newline='\n', encoding='utf-8') as f: f.write('#!/bin/sh\nexit 6\n')
                os.chmod(os.path.join(path, n), 0o755)
            with unittest.mock.patch.dict(os.environ, {'PATH': path}), unittest.mock.patch.object(build_game.time, 'sleep', lambda s: None), \
                    contextlib.redirect_stdout(io.StringIO()) as out:
                if cc:
                    b.fetch()
                    self.assertIn('TOOL linker warn cc', out.getvalue())
                    self.assertIsNone(b.linker())
                    self.assertEqual(b.fetched(), {})
                    self.assertEqual(b.link_id()[0], 'cc')
                    without, self.t = b.link_id(), tempfile.mkdtemp(dir=self.t)
                    self.assertNotEqual(self.linux_build().link_id(), without)   # a later build with Zig links again
                    self.assertIn('rpath', b.env()['CARGO_ENCODED_RUSTFLAGS'])
                else:
                    with self.assertRaises(build_game.Fail): b.fetch()
                    self.assertIn('MISSING zig-x86_64', out.getvalue())

    @unittest.skipIf(os.name == 'nt', 'Linux only')
    def test_linux_zig_with_a_wrong_checksum_or_another_tool_missing(self):
        # never the cc: a downloaded file that is not the pinned one, and any other tool that cannot be downloaded
        path = os.path.join(self.t, 'path')
        os.makedirs(path)
        for curl, tool, text in (('for a; do o=$p; p=$a; [ "$o" = -o ] && echo other > "$a"; done; exit 0', 'zig-linux', 'checksum'), ('exit 6', 'jdk-linux', 'download failed')):
            self.t = tempfile.mkdtemp(dir=self.t)
            b = self.linux_build(pinned=False)
            b.tools = {tool: b.tools[tool]}
            for n, body in (('curl', curl), ('cc', 'exit 0')):
                with open(os.path.join(path, n), 'w', newline='\n', encoding='utf-8') as f: f.write('#!/bin/sh\n%s\n' % body)
                os.chmod(os.path.join(path, n), 0o755)
            with unittest.mock.patch.dict(os.environ, {'PATH': path}), unittest.mock.patch.object(build_game.time, 'sleep', lambda s: None), \
                    contextlib.redirect_stdout(io.StringIO()) as out, self.assertRaises(build_game.Fail) as e:
                b.fetch()
            self.assertIn(text, str(e.exception))
            self.assertNotIn('TOOL', out.getvalue())
            self.assertEqual([f for f in os.listdir(os.path.join(b.cache, 'downloads')) if f != 'MISSING.txt'], [])

    def test_crate_licences_refuses(self):
        import crate_licences as c
        self.assertEqual(c.choose('Apache-2.0 OR MIT', 'x'), 'MIT')
        self.assertEqual(c.choose('Zlib', 'x'), 'Zlib')
        for bad in ('GPL-3.0-only', 'MIT AND GPL-2.0', 'LGPL-2.1 OR MPL-2.0', '', None):
            with self.assertRaises(c.Fail): c.choose(bad, 'x')
        with self.assertRaises(c.Fail): c.text_of(self.t, 'MIT', 'x')              # no file
        with open(os.path.join(self.t, 'LICENSE-MIT'), 'w', newline='\n', encoding='utf-8') as f: f.write('')
        with self.assertRaises(c.Fail): c.text_of(self.t, 'MIT', 'x')              # an empty one
        with open(os.path.join(self.t, 'LICENSE-MIT'), 'w', newline='\n', encoding='utf-8') as f: f.write('Permission ' * 40)
        self.assertTrue(c.text_of(self.t, 'MIT', 'x').startswith('Permission'))
        with self.assertRaises(c.Fail): c.text_of(self.t, 'Zlib', 'x')             # only the other licence's text

    def test_glibc_floor(self):
        # below 2.29 the old pow / exp / log are linked, whose last bit can differ
        self.assertGreaterEqual(tuple(int(x) for x in build_game.GLIBC.split('.')), (2, 29))

    def test_install_hints(self):
        f = os.path.join(self.t, 'os-release')
        for text, what, want in (('ID=arch\n', 'cc', ' (sudo pacman -S --needed gcc)'), ('ID="nobara"\nID_LIKE="rhel fedora"\n', 'curl', ' (sudo dnf install curl)'),
                                 ('ID=ubuntu\nID_LIKE=debian\n', 'cc', ' (sudo apt install gcc libc6-dev)'), ('ID=steamos\nID_LIKE=arch\n', 'cc', ''), ('ID=other\n', 'cc', ''), ('', 'curl', '')):
            with open(f, 'w', newline='\n', encoding='utf-8') as h: h.write(text)
            self.assertEqual(build_game.install_hint(what, f), want, text)
        self.assertEqual(build_game.install_hint('cc', f + '-none'), '')

    def test_unpacks_tar_xz(self):
        import tarfile
        b = build_game.Build.__new__(build_game.Build)
        b.cache, b.own = self.t, {}
        b.tools = {'zig-linux': {'url': 'https://example.invalid/z.tar.xz', 'unpack': 'tar.xz'}}
        os.makedirs(os.path.join(self.t, 'downloads'))
        with tarfile.open(os.path.join(self.t, 'downloads', 'z.tar.xz'), 'w:xz') as tf:
            i = tarfile.TarInfo('zig-x/zig'); i.size, i.mode = 3, 0o755
            tf.addfile(i, io.BytesIO(b'zig'))
        with contextlib.redirect_stdout(io.StringIO()): b.unpack()
        self.assertTrue(os.access(os.path.join(b.root('zig-linux'), 'zig'), os.X_OK))
        with open(os.path.join(self.t, 'downloads', 'z.tar.xz'), 'wb') as f: f.write(b'')
        with self.assertRaises(build_game.Fail), contextlib.redirect_stdout(io.StringIO()): b.unpack()

    def setUp(self):
        self.t = tempfile.mkdtemp(prefix='renowhere-buildfiles-')
        self.addCleanup(lambda: build_game.rmtree_rw(self.t, ignore_errors=True))

    def test_plain_rmtree_fails_rmtree_rw_works(self):
        if os.name != 'nt' and os.geteuid() == 0: self.skipTest('root ignores permissions')
        p = readonly_tree(self.t)
        with self.assertRaises(OSError): shutil.rmtree(p)
        for mod in (build_game, decompile_game):
            p = readonly_tree(tempfile.mkdtemp(dir=self.t))
            mod.rmtree_rw(p)
            self.assertFalse(os.path.exists(p), mod.__name__)

    def test_ignore_errors_on_a_missing_tree(self):
        build_game.rmtree_rw(os.path.join(self.t, 'none'), ignore_errors=True)
        with self.assertRaises(OSError): build_game.rmtree_rw(os.path.join(self.t, 'none'))

    def test_copyfile_drops_the_read_only_mode(self):
        src = os.path.join(self.t, 'store.exe')
        with open(src, 'wb') as f: f.write(b'MZ')
        os.chmod(src, stat.S_IREAD)
        dst = os.path.join(self.t, 'copy.exe')
        shutil.copyfile(src, dst)   # as decompile_game.py step 2
        self.assertTrue(os.access(dst, os.W_OK))


if __name__ == '__main__':
    unittest.main()
