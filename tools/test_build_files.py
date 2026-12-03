#!/usr/bin/env python3
"""Tests for the build tools' file handling (2026-12-02, N150 rc1: WinError 5 deleting a read-only bugs.exe copy):
rmtree_rw deletes a tree with read-only files and folders (POSIX refuses through the folder, Windows through the file),
and the decompile's copy of the game exe does not keep a read-only mode. Run: python3 tools/test_build_files.py"""
import os, shutil, stat, sys, tempfile, unittest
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
        with open(os.path.join(src, 'a.txt'), 'w') as f: f.write('x')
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
