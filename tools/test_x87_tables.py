#!/usr/bin/env python3
"""Tests of the export lint's format check of the x87 helper tables (tools/editions/x87helpers.<edition>.tsv,
export_public.x87_table_findings): the shipped tables pass, a row or comment with byte content or another form fails.
Synthetic rows only. Run: python3 tools/test_x87_tables.py"""
import os, sys, unittest
TOOLS = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, TOOLS)
import export_public as e

KEY = '# x87gen helper table (tools/x87gen.py) for bugs.exe Test v1.0, sha256 ' + '0' * 64
GOOD = [KEY, '# a comment naming the C runtime\'s _matherr hook at 00401000, 2026-12-07',
        'entry\tacos\t00401000\tfpu_args=1\tsha256=' + 'ab' * 32, 'role\t00402000\tmatherr',
        'import\t00403000\tRaiseException\tpanic', 'import\t00403004\tRaiseException\tnoop\targs=4\tret=0',
        'global\t00404000\t4', 'const\t00405000\t48', '']


class X87Tables(unittest.TestCase):
    def bad(self, *lines):
        return e.x87_table_findings(GOOD[:-1] + list(lines))

    def test_shipped_tables_pass(self):
        for ed in ('us16', 'eu10'):
            text = open(os.path.join(TOOLS, 'editions', 'x87helpers.%s.tsv' % ed), encoding='utf-8').read()
            self.assertEqual(e.x87_table_findings(text.split('\n')[:-1]), [], ed)

    def test_synthetic_good(self):
        self.assertEqual(e.x87_table_findings(GOOD), [])

    def test_rows_with_bytes_fail(self):
        self.assertTrue(self.bad('const\t00405000\t8\td9e8dc05'))                 # a bytes column
        self.assertTrue(self.bad('const\t00405000\t0000e03f'))                    # bytes instead of a length
        self.assertTrue(self.bad('bytes\t00405000\td9 e8 dc 05'))                 # a row kind of its own
        self.assertTrue(self.bad('entry\tacos\t00401000\tfpu_args=1\tsha256=' + 'ab' * 31))   # not a sha256
        self.assertTrue(self.bad('entry\tacos\t00401000\tfpu_args=1\tsha256=' + 'ab' * 32 + '\tcode=d9e8'))

    def test_comments_with_bytes_fail(self):
        self.assertTrue(self.bad('# the constant is 0x3fe00000'))
        self.assertTrue(self.bad('# bytes: d9 e8 dc 05'))
        self.assertTrue(self.bad('# value 3fe0000000000000'))
        self.assertTrue(self.bad('# fld1 = d9e8'))

    def test_other_forms_fail(self):
        self.assertTrue(self.bad('role\t00402000\tsincos'))                       # role outside the fixed list
        self.assertTrue(self.bad('import\t00403000\tWriteFile\tnoop'))            # import outside the fixed list
        self.assertTrue(self.bad('entry\tsin\t00401000\tfpu_args=1\tsha256=' + 'ab' * 32))
        self.assertTrue(self.bad('global\t4b1e0c\t4'))                            # address not 8 digits
        self.assertTrue(self.bad('global\t00404000\t0x4'))                         # length not decimal
        self.assertTrue(self.bad('global 00404000 4'))                             # not tab-separated
        self.assertTrue(e.x87_table_findings(['# x87gen helper table'] + GOOD[1:]))   # no key line
        self.assertTrue(e.x87_table_findings([KEY, '']))                           # no entry


if __name__ == '__main__':
    unittest.main()
