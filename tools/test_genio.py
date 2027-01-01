#!/usr/bin/env python3
"""test_genio.py: tool output is the same bytes on every OS (DM rule 2026-12-07, after a Windows build wrote CRLF and a full
C:\\ path into a generated header). Path labels, LF/UTF-8 writes, x87gen's own label pinned to genio's, and the export
lint's gen-io rule (positive and negative). Hand-written."""
import os, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import genio
import export_public


class GenIO(unittest.TestCase):
    def test_path_label_posix_and_windows(self):
        for p in ('C:\\rn\\game\\bin\\bugs.exe', '/home/x/game/bin/bugs.exe', 'bugs.exe', 'game\\bin/bugs.exe'):
            self.assertEqual(genio.path_label(p), 'bugs.exe')
        self.assertEqual(genio.path_label('C:\\runs\\r1\\'), 'r1')

    def test_open_out_writes_lf_utf8(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, 'x.rs')
            with genio.open_out(p) as f:
                f.write('a\nü\n')
            with open(p, 'rb') as f:
                self.assertEqual(f.read(), 'a\nü\n'.encode('utf-8'))

    def test_x87gen_exe_label_is_path_label(self):
        import x87gen
        for p in ('C:\\rn\\game\\bin\\bugs.exe', '/home/x/game/bin/bugs.exe', 'bugs.exe'):
            self.assertEqual(x87gen.exe_label(p), genio.path_label(p))

    def test_c2rs_source_label_from_a_windows_path(self):
        # the label c2rs writes into every generated function's header
        import c2rs
        src = open(c2rs.__file__, encoding='utf-8').read()
        self.assertIn("'src': genio.path_label(a[0])", src)
        self.assertEqual(genio.path_label('C:\\b\\decomp\\dec2\\00401000.c'), '00401000.c')

    def test_gen_io_rule(self):
        bad = export_public.gen_io_bad
        self.assertTrue(bad("open(out, " + "'w').write(s)"))
        self.assertTrue(bad("with open(p, " + "'a', newline='\\n') as f:"))
        self.assertTrue(bad('open(p, ' + '"w", encoding="utf-8")'))
        self.assertTrue(bad("name = src.split('/" + "')[-1]"))
        self.assertTrue(bad("args.exe.rsplit('/" + "', 1)[-1]"))
        self.assertFalse(bad("open(out, 'w', newline='\\n', encoding='utf-8').write(s)"))
        self.assertFalse(bad("open(out, 'wb').write(b)"))
        self.assertFalse(bad("genio.path_label(src)"))

    def test_text_writes(self):
        w = lambda s: export_public.text_writes(s.replace('OPEN', 'open'))
        for bad in ["OPEN(p, 'w').write(s)", "OPEN(p,\n     'w',\n     encoding='utf-8')", "OPEN(p, mode='a', newline='')", "path.OPEN('w')",
                    "path.write_text(s, encoding='utf-8')", "os.fdOPEN(f, 'w')", "io.OPEN(p, 'r+')", "with OPEN(p, 'x') as f: pass"]:
            self.assertEqual(w(bad), [1], bad)
        for good in ["OPEN(p, 'w', newline='\\n', encoding='utf-8')", "OPEN(p, 'wb')", "OPEN(p)", "OPEN(p, 'r', encoding='utf-8')", "path.OPEN()",
                     "path.write_bytes(b)", "tarfile.OPEN(p, 'w:gz')", "zipfile.ZipFile(p, 'w')", "path.write_text(s, encoding='utf-8', newline='\\n')", ""]:
            self.assertEqual(w(good), [], good)

    def test_every_tool_follows_the_rule(self):
        found = []
        for d, _, fs in os.walk(HERE):
            for f in fs:
                if f.endswith('.py'):
                    p = os.path.join(d, f)
                    if os.sep + 'private' + os.sep not in p and f != 'package.py':   # these run on the developer's Linux only
                        found += ['%s:%d' % (os.path.relpath(p, HERE), n) for n in export_public.text_writes(open(p, encoding='utf-8').read())]
                    for n, line in enumerate(open(p, encoding='utf-8').read().split('\n'), 1):
                        if export_public.gen_io_bad(line):
                            found.append('%s:%d' % (os.path.relpath(p, HERE), n))
        self.assertEqual(found, [])


if __name__ == '__main__':
    unittest.main()
