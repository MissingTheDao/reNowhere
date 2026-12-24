"""genio.py: the one place generator tools get the bytes of their output right on every OS (a2m, 2026-12-07; DM rule
after a Windows build wrote CRLF and a full C:\\ path into a generated header).
- path_label(p): the last part of a POSIX or Windows path, for names that reach generated output.
- open_out(path, mode='w'): a text output file, LF line ends and UTF-8 whatever the OS.
reNowhere copy of a2m tools/genio.py (c4f1b49); tools/ is flat, scripts import it directly. x87gen.py keeps its own
exe_label (vendored verbatim from a2m); test_genio.py pins it to path_label."""
import re


def path_label(p):
    """'C:\\a\\b\\bugs.exe', '/a/b/bugs.exe', 'bugs.exe' and 'dir/' -> the last name."""
    return re.split(r'[\\/]', p.rstrip('\\/'))[-1]


def open_out(path, mode='w'):
    return open(path, mode, newline='\n', encoding='utf-8')
