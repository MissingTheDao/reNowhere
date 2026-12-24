#!/usr/bin/env python3
"""Tests for the build tools' file handling (2026-12-02, N150 rc1: WinError 5 deleting a read-only bugs.exe copy):
rmtree_rw deletes a tree with read-only files and folders (POSIX refuses through the folder, Windows through the file),
and the decompile's copy of the game exe does not keep a read-only mode. Run: python3 tools/test_build_files.py"""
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
