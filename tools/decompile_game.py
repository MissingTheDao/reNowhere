#!/usr/bin/env python3
"""decompile_game.py (option C): the player's own bugs.exe -> the decompile layout tools/gen_game.py reads (WORK/dec2,
dec3, dec5, globaltypes.tsv, scripts/gl_protos.txt), with Ghidra 12.2 headless and the scripts in tools/ghidra.
globaltypes.tsv (the decompiler's type of each global per function) is made here from the player's exe, never shipped.
Usage: decompile_game.py --ghidra GHIDRA_DIR --exe bugs.exe [--work ../decomp] [--keep-project]
Drafted by the local model from a spec; reviewed (Windows launcher, absolute project path, step lines)."""
import tempfile
import os
import sys
import hashlib
import shutil
import subprocess

# the example folder of the messages that ask for a plain data folder (per system; launcher build::PLAIN_EXAMPLE)
PLAIN_EXAMPLE = 'C:\\Games\\reNowhere' if os.name == 'nt' else '~/Games/reNowhere'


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
import argparse

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--ghidra', required=True)
    parser.add_argument('--exe', required=True)
    parser.add_argument('--work', default='../decomp')
    parser.add_argument('--keep-project', action='store_true')
    parser.add_argument('--write-manifest', nargs=2, metavar=('PATHS', 'OUT'),
                        help='developer: write the decompile manifest of the paths listed in PATHS (one per line; dir/ = its .c names)')
    parser.add_argument('--limit', type=int, default=120, help='seconds the decompiler may take for one function')
    args = parser.parse_args()
    os.environ['RENOWHERE_DECOMPILE_SECONDS'] = str(args.limit)   # read by the scripts in tools/ghidra

    ghidra_dir = ghidra_safe(args.ghidra)
    exe_path = args.exe
    work_dir = os.path.abspath(args.work) if os.path.isabs(args.work) else args.work
    exe_path = os.path.abspath(exe_path)
    keep_project = args.keep_project

    # Change to port4 directory
    port4_dir = ghidra_safe(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))   # the scripts (tools/ghidra)
    os.chdir(port4_dir)
    work_dir = os.path.abspath(work_dir)
    os.makedirs(work_dir, exist_ok=True)   # a short name exists only for an existing folder
    work_dir = ghidra_safe(work_dir)
    # exe_path is only hashed and copied by Python; Ghidra imports the copy in the work folder
    headless = os.path.join(ghidra_dir, 'support', 'analyzeHeadless.bat' if os.name == 'nt' else 'analyzeHeadless')

    # Step 1: Hash check: the edition (tools/edition.py); another edition than US v1.6 is renamed to US addresses below
    print('decompile: 1/9 exe hash', flush=True)
    sys.path.insert(0, os.path.join(port4_dir, 'tools'))
    import edition
    ed = edition.identify(exe_path)
    if ed is None:
        print("unsupported bugs.exe (sha256 %s); supported: %s" % (edition.sha_file(exe_path),
              ', '.join(e[2] for e in edition.EDITIONS.values())))
        sys.exit(2)
    emap = edition.load(ed)
    print('edition: %s' % edition.EDITIONS[ed][2], flush=True)

    # Step 2: Fresh layout
    print('decompile: 2/9 fresh work dir', flush=True)
    for d in [f'{work_dir}/dec2', f'{work_dir}/dec3', f'{work_dir}/dec5', f'{work_dir}/dec2n', f'{work_dir}/dec3n',
              f'{work_dir}/dec5n', f'{work_dir}/proj']:
        if os.path.exists(d):
            rmtree_rw(d)
    os.makedirs(f'{work_dir}/proj', exist_ok=True)
    # copyfile: the file only, not its mode (the installed bugs.exe is a read-only disc-store file, 0.3.0)
    shutil.copyfile(exe_path, f'{work_dir}/proj/bugs.exe')
    proj, link_dir = project_location(f'{work_dir}/proj')

    def lst(name):
        """a function list for the Ghidra scripts, in this edition's addresses"""
        src = os.path.abspath(os.path.join('tools/ghidra', name))
        if emap is None:
            return src
        os.makedirs(f'{work_dir}/lists', exist_ok=True)
        dst = os.path.abspath(f'{work_dir}/lists/{name}')
        edition.translate_list(src, dst, emap)
        return dst
    def pin_args():
        """ApplyPins.java with the listing facts Ghidra's analysis does not settle the same way on every run
        (tools/ghidra/pins.txt, US addresses) and, for another edition, the places where its code order leaves a
        different listing than the US one (tools/editions/<ed>.pins.tsv), in this edition's addresses"""
        pins = os.path.abspath('tools/ghidra/pins.txt')
        if emap is not None:
            dst = os.path.abspath(f'{work_dir}/lists/pins.txt')
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            edition.translate_pins([pins, os.path.abspath('tools/editions/%s.pins.tsv' % ed)], dst, emap)
            pins = dst
        return ['-postScript', 'ApplyPins.java', pins]
    if emap is not None:   # RenderDecomp.java's CRT helpers (_chkstk, acos, __ftol, pow)
        os.environ['RENOWHERE_CRT_MAP'] = ','.join('%x=%x' % (u, emap.us2ed(u)) for u in (0x450e20, 0x451530, 0x44fd40, 0x451310))

    # Step 3: Import + analysis + post-scripts
    print('decompile: 3/9 Ghidra import, analysis, full decompile (minutes)', flush=True)
    cmd = [
        headless,
        proj,
        'game',
        '-import',
        os.path.abspath(f'{work_dir}/proj/bugs.exe'),
        '-overwrite',
        '-scriptPath',
        os.path.abspath('tools/ghidra'),
        '-postScript',
        'AddMissing.java',
    ] + pin_args() + [
        '-postScript',
        'DecompAll.java',
        os.path.abspath(f'{work_dir}/dec2')
    ]
    log_path = f'{work_dir}/ghidra_3.log'
    run_with_log(cmd, log_path)
    log3 = open(log_path, encoding='utf-8', errors='replace').read()
    if 'ApplyPins: data' not in log3 or 'pins not applied' in log3:
        print(f"Ghidra did not apply the listing pins; see log: {log_path}")
        sys.exit(1)

    # Step 4: Render re-decompile
    print('decompile: 4/9 render re-decompile', flush=True)
    cmd = [
        headless,
        proj,
        'game',
        '-process',
        'bugs.exe',
        '-readOnly',
        '-noanalysis',
        '-scriptPath',
        os.path.abspath('tools/ghidra'),
        '-postScript',
        'RenderDecomp.java',
        os.path.abspath('tools/c2rs_in/glslots.tsv'),
        os.path.abspath('tools/ghidra/gl_protos.txt'),
        lst('dec3_fns.txt'),
        os.path.abspath(f'{work_dir}/dec3'),
        lst('dec3_commit.txt'),
        lst('render_sigs.txt'),
        lst('com_fns.txt'),
        os.path.abspath(f'{work_dir}/globaltypes_render.tsv'),
        os.path.abspath(f'{work_dir}/dec3n')
    ]
    log_path = f'{work_dir}/ghidra_4.log'
    run_with_log(cmd, log_path)

    # Step 5: Loader re-decompile
    print('decompile: 5/9 loader re-decompile', flush=True)
    cmd = [
        headless,
        proj,
        'game',
        '-process',
        'bugs.exe',
        '-readOnly',
        '-noanalysis',
        '-scriptPath',
        os.path.abspath('tools/ghidra'),
        '-postScript',
        'RenderDecomp.java',
        os.path.abspath('tools/c2rs_in/glslots.tsv'),
        os.path.abspath('tools/ghidra/gl_protos.txt'),
        lst('dec5_fns.txt'),
        os.path.abspath(f'{work_dir}/dec5'),
        lst('loader_commit.txt'),
        lst('loader_sigs.txt'),
        lst('com_fns.txt'),
        os.path.abspath(f'{work_dir}/globaltypes_loader.tsv'),
        os.path.abspath(f'{work_dir}/dec5n')
    ]
    log_path = f'{work_dir}/ghidra_5.log'
    run_with_log(cmd, log_path)

    # Step 5b: the functions with x87 compares again with the NaN terms kept (c2rs reads their NaN results there)
    print('decompile: 5/9 NaN compares', flush=True)
    cmd = [headless, proj, 'game', '-process', 'bugs.exe', '-readOnly', '-noanalysis',
           '-scriptPath', os.path.abspath('tools/ghidra'), '-postScript', 'NanDecomp.java',
           lst('nan_fns.txt'), os.path.abspath(f'{work_dir}/dec2n')]
    run_with_log(cmd, f'{work_dir}/ghidra_5b.log')

    # Step 6: Newlines
    print('decompile: 6/9 LF newlines', flush=True)
    def replace_newlines(path):
        for root, _, files in os.walk(path):
            for file in files:
                if file.endswith('.c'):
                    file_path = os.path.join(root, file)
                    with open(file_path, 'rb') as f:
                        content = f.read()
                    if b'\r\n' in content:
                        with open(file_path, 'wb') as f:
                            f.write(content.replace(b'\r\n', b'\n'))
    replace_newlines(f'{work_dir}/dec2')
    replace_newlines(f'{work_dir}/dec3')
    replace_newlines(f'{work_dir}/dec5')
    for d in ('dec2n', 'dec3n', 'dec5n'):
        replace_newlines(f'{work_dir}/{d}')

    # Step 7: Type tables
    print('decompile: 7/9 type tables', flush=True)
    # the decompiler's type of each global per function, made here from the player's own exe (never shipped)
    cmd = [headless, proj, 'game', '-process', 'bugs.exe', '-readOnly', '-noanalysis',
           '-scriptPath', os.path.abspath('tools/ghidra'), '-postScript', 'GlobalTypes.java',
           lst('globaltypes_fns.txt'), os.path.abspath(f'{work_dir}/globaltypes.tsv')]
    run_with_log(cmd, f'{work_dir}/ghidra_7.log')
    if emap is not None:
        # every code address of this edition -> the US one: file names, FUN_/LAB_/switch labels, the type tables
        missing, orphans = edition.normalize_decomp(work_dir, emap)
        print('normalized to US addresses: %d edition-only addresses kept (%s), files without a US address: %s'
              % (len(missing), ' '.join('%08x' % x for x in sorted(missing)[:12]), ' '.join(orphans) or 'none'), flush=True)
    # plus, for the functions in globaltypes_render.txt, their types in the render re-decompile's state (step 4)
    render_fns = {l.strip() for l in open('tools/ghidra/globaltypes_render.txt') if l.strip() and not l.startswith('#')}
    with open(f'{work_dir}/globaltypes.tsv', 'a', encoding='utf-8', newline='\n') as out:
        for row in open(f'{work_dir}/globaltypes_render.tsv'):
            if row.split('\t', 1)[0] in render_fns:
                out.write(row)
    os.makedirs(f'{work_dir}/scripts', exist_ok=True)
    shutil.copyfile('tools/ghidra/gl_protos.txt', f'{work_dir}/scripts/gl_protos.txt')

    # Step 8: Counts
    print('decompile: 8/9 counts', flush=True)
    dec2_count = sum(1 for root, _, files in os.walk(f'{work_dir}/dec2') for file in files if file.endswith('.c'))
    dec3_count = sum(1 for root, _, files in os.walk(f'{work_dir}/dec3') for file in files if file.endswith('.c'))
    dec5_count = sum(1 for root, _, files in os.walk(f'{work_dir}/dec5') for file in files if file.endswith('.c'))
    print(f"dec2: {dec2_count} files")
    print(f"dec3: {dec3_count} files")
    print(f"dec5: {dec5_count} files")
    if dec2_count < 960:
        print("dec2 has fewer than 960 .c files")
        sys.exit(3)
    if dec3_count != 38:
        print("dec3 does not have 38 .c files")
        sys.exit(3)
    if dec5_count != 129:
        print("dec5 does not have 129 .c files")
        sys.exit(3)

    # Step 9: Cleanup
    print('decompile: 9/9 done', flush=True)
    if link_dir:
        rmtree_rw(link_dir)   # the link folder only (rmtree does not follow the symlink inside)
    if not keep_project:
        rmtree_rw(f'{work_dir}/proj')

    # the decompile manifest (tools/ghidra/decomp.sha256) is a diagnostic: the generated sources are the check
    # (tools/ghidra/gen.sha256, build_game.py), and gen absorbs known per-machine variants of its inputs (Windows:
    # 0x41da00's stack frame, globaltypes row order; 2026-12-01). The build logs which manifest rows differed per attempt.
    if args.write_manifest:
        paths = [l.strip() for l in open(args.write_manifest[0]) if l.strip()]
        with open(args.write_manifest[1], 'w', encoding='utf-8', newline='\n') as f:
            f.write(''.join('%s  %s\n' % (manifest_hash(work_dir, p), p) for p in paths))
        print('decompile manifest: %d entries' % len(paths))
        return
    ref = 'tools/ghidra/decomp.sha256' if emap is None else 'tools/editions/decomp.%s.sha256' % ed
    if os.path.isfile(ref):
        bad = [p for h, p in (l.rstrip('\n').split('  ', 1) for l in open(ref) if l.strip()) if manifest_hash(work_dir, p) != h]
        if bad:
            print('decompile differs from the reference in %d files: %s' % (len(bad), ' '.join(bad)), flush=True)
            return
        print('decompile matches the reference', flush=True)


def manifest_hash(work, rel):
    """sha256 of a decompile file; for 'dir/' the sorted names of its .c files (the generation derives function
    ranges from them); 'missing' when absent"""
    p = os.path.join(work, rel)
    if rel.endswith('/'):
        if not os.path.isdir(p):
            return 'missing'
        names = '\n'.join(sorted(f for f in os.listdir(p) if f.endswith('.c')))
        return hashlib.sha256(names.encode()).hexdigest()
    if not os.path.isfile(p):
        return 'missing'
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()

def has_dot_part(path):
    return any(part.startswith('.') for part in os.path.abspath(path).split(os.sep))


# Ghidra 12.2's rule for every element of a local project path (NamingUtilities.checkName via
# GhidraURL.checkLocalAbsolutePath; Framework/FileSystem and Framework/Project sources of the pinned release): not blank,
# not starting with '.', each code point a letter or digit (Java Character.isLetterOrDigit: Unicode L*, Nd) or one of
# these ASCII symbols. N150 S5-10 2026-12-02: "Bob’s" (U+2019) refused, "Jürgen" accepted.
GHIDRA_NAME_SYMBOLS = set('.-=@ _()[]~+')

def ghidra_name_problem(path, dots=True):
    """the first character (or 'blank' / a leading '.') of `path` Ghidra 12.2 refuses in a path element, else None;
    dots=False skips the leading-'.' rule (the project link of project_location handles those on POSIX)"""
    import unicodedata, re
    p = path.replace('\\', '/')
    if not (p.startswith('/') or re.match(r'^[A-Za-z]:/', p)):
        p = os.path.abspath(path).replace('\\', '/')
    if p.startswith('//'):
        parts = p[2:].split('/')
    elif re.match(r'^[A-Za-z]:', p):
        parts = p[3:].split('/')
    else:
        parts = p[1:].split('/')
    while parts and parts[-1] == '':   # Java's split drops trailing empty strings
        parts.pop()
    for e in parts:
        if not e.strip():
            return 'blank'
        if dots and e.startswith('.'):
            return '.'
        for ch in e:
            if unicodedata.category(ch)[0] == 'L' or unicodedata.category(ch) == 'Nd':
                continue
            if ord(ch) <= 0x7f and ch in GHIDRA_NAME_SYMBOLS:
                continue
            return ch
    return None

def short_path(path):
    """Windows: the 8.3 short form of an existing path (GetShortPathNameW), else None"""
    if os.name != 'nt':
        return None
    import ctypes
    from ctypes import wintypes
    f = ctypes.windll.kernel32.GetShortPathNameW
    f.argtypes = [wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD]
    f.restype = wintypes.DWORD
    n = f(path, None, 0)
    if n == 0:
        return None
    buf = ctypes.create_unicode_buffer(n)
    return buf.value if f(path, buf, n) else None

def pick_ghidra_path(path, short, windows):
    """the form of `path` to give Ghidra, or (None, the offending character): the path itself when it passes Ghidra's
    rule (and, on Windows, is plain ASCII: analyzeHeadless.bat goes through cmd, which breaks on any non-ASCII character,
    N150 S5-6 "Jürgen Spiele"), else on Windows its 8.3 short form if that does; elsewhere no leading-'.' rule (the
    project link of project_location handles those). Since 2026-12-02 the launcher puts the build folder on a plain path
    (build_root_for), so the short form is only a fallback."""
    def ok(p):
        return p is not None and (not windows or p.isascii()) and ghidra_name_problem(p, dots=windows) is None
    # the path itself when it is plain (the launcher puts the build folder on such a path, build_root_for); the 8.3 form
    # only as a fallback: Research S5-10 2026-12-02 saw the bat / Java turn short names back into long ones
    if ok(path):
        return path, None
    if windows and ok(short):
        return short, None
    bad = ghidra_name_problem(path, dots=windows)
    if bad is None and windows:
        bad = next(ch for ch in path if not ch.isascii())
    return None, bad

def ghidra_safe(path):
    """`path` as Ghidra can use it (pick_ghidra_path), the same folder inside the data folder; else the decompile stops
    here with the character named (DM 2026-12-02: no fallback outside the data folder)"""
    path = os.path.abspath(path)
    use, bad = pick_ghidra_path(path, short_path(path), os.name == 'nt')
    if use is not None:
        return use
    what = 'an empty folder name' if bad == 'blank' else ('a folder name starting with "."' if bad == '.' else 'the character "%s" (U+%04X)' % (bad, ord(bad)))
    sys.exit("The data folder's path contains %s, which the decompiler (Ghidra) cannot use: %s\n"
             "Move reNowhere's data folder to a folder without it (e.g. %s)." % (what, path, PLAIN_EXAMPLE))

def project_location(path):
    """Ghidra 12.2 refuses a project location with a path element starting with '.' ("Path element starting with '.' is
    not permitted"), and the default Linux data folder is ~/.local/share/renowhere. Returns (location, link folder or
    None): such a location is reached through a symlink in a fresh dot-free temporary folder (the project itself stays in
    the build cache). Review 2026-12-01: the caller removes only that link folder, never the project."""
    path = os.path.abspath(path)
    if not has_dot_part(path):
        return path, None
    if os.name == 'nt':
        sys.exit("The build cache path has a folder starting with '.', which Ghidra cannot use: " + path)
    base = next((d for d in (tempfile.gettempdir(), '/tmp', '/var/tmp') if os.path.isdir(d) and not has_dot_part(d)), None)
    if base is None:
        sys.exit("No temporary folder without a '.' folder in its path for Ghidra's project link")
    link_dir = tempfile.mkdtemp(prefix='renowhere-ghidra-', dir=base)
    link = os.path.join(link_dir, 'proj')
    os.symlink(path, link)
    return link, link_dir

# no growth of the log for this long: the run is taken as hung. Longest quiet stretch measured: 40 s (N150, ghidra_3,
# 2026-12-02; main PC 10 s); 300 s leaves room for slower PCs and virus scanning and reports a hang within 5 minutes
STALL_SECONDS = 300
# a run whose log ends with its final line gets this long to exit by itself (normal: 1-3 s), then it is stopped and counts as finished
EXIT_SECONDS = 30
POLL_SECONDS = 5
# a stopped run must be gone within this time (kill_tree's own taskkill has its 60 s before)
STOP_SECONDS = 30
# exit code: the decompiler gave up on a function (its time limit, an error): the result is unusable, build_game.py tries again with
# more time (review 2026-12-23: it was recorded as done, and every Retry then failed on it until the cache was deleted)
INCOMPLETE = 6

def finished(log_path, read_only):
    """the log's last line (Java's own warnings aside) is the run's final one. Import: 'Import succeeded', after the project was
    saved. Read-only: nothing is saved, so the script's own '<name> done' (its files are closed by then) or the line after it"""
    import re
    try:
        with open(log_path, encoding='utf-8', errors='replace') as f:
            lines = [l for l in f.read().split('\n') if l.strip() and 'VM warning' not in l]
    except OSError:
        return False
    end = r'REPORT: Discarding changes to |\.java> \w+ done \(GhidraScript\)' if read_only else r'REPORT: Import succeeded \('
    return bool(lines) and re.search(end, lines[-1]) is not None

def kill_tree(p):
    """the process and its children (Windows: the java under a launcher; taskkill from System32 by full path)"""
    try:
        if os.name == 'nt':
            tk = os.path.join(os.environ.get('SystemRoot', r'C:\Windows'), 'System32', 'taskkill.exe')
            subprocess.run([tk, '/F', '/T', '/PID', str(p.pid)], stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
        else:
            os.killpg(p.pid, 9)
    except Exception:
        p.kill()

def stop_run(p, log_path):
    """stops the run; one that cannot be stopped ends the build with an error instead of waiting for it forever (review 2026-12-23)"""
    kill_tree(p)
    try:
        p.wait(timeout=STOP_SECONDS)
        return
    except subprocess.TimeoutExpired:
        p.kill()   # taskkill reports a failure by its exit code only
    try:
        p.wait(timeout=STOP_SECONDS)
    except subprocess.TimeoutExpired:
        print("Ghidra (process %d) could not be stopped. Restart the computer, then try again. See log: %s" % (p.pid, log_path), flush=True)
        sys.exit(1)

def incomplete(log_path):
    """the functions the scripts reported as not decompiled ('<script>.java> INCOMPLETE <entry> <reason>'), whole lines only"""
    import re
    with open(log_path, encoding='utf-8', errors='replace') as f:
        return re.findall(r'\.java> INCOMPLETE (\S+ [a-z ]*[a-z])\b[^\n]*\n', f.read())

def run_with_log(cmd, log_path):
    """one Ghidra run, never blocking: stdin closed (no "Press any key" can wait), and a run whose log does not grow for
    STALL_SECONDS is stopped with an error naming the log (N150 S5-10, 2026-12-02: the bat's pause waited forever). Under stock
    Wine Java now and then never exits after the finished run (its window toolkit hangs in the shutdown; RC step 9, 2026-12-22):
    such a run is stopped after EXIT_SECONDS and counts as finished; the generated sources are checked against the reference later"""
    import time
    env = os.environ.copy()
    if 'GHIDRA_HEADLESS_MAXMEM' not in env:
        env['GHIDRA_HEADLESS_MAXMEM'] = '4G'
    os.environ['GHIDRA_HEADLESS_MAXMEM'] = env['GHIDRA_HEADLESS_MAXMEM']
    # one function may be quiet for its whole time limit (120 s, the scripts' default, is inside STALL_SECONDS)
    stall = STALL_SECONDS + max(0, int(env.get('RENOWHERE_DECOMPILE_SECONDS') or 120) - 120)
    with open(log_path, 'w', newline='\n', encoding='utf-8') as log:
        kw = {'start_new_session': True} if os.name != 'nt' else {'creationflags': 0x00000200}   # CREATE_NEW_PROCESS_GROUP
        p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=log, stderr=log, env=env, **kw)
        last, size, gap, stopped = time.time(), -1, 0.0, False
        while p.poll() is None:
            time.sleep(POLL_SECONDS)
            try:
                n = os.path.getsize(log_path)
            except OSError:
                n = size
            if n != size:
                gap = max(gap, time.time() - last)
                last, size = time.time(), n
                # the first function over its time limit makes the run unusable: the next one gets more time at once, and a
                # decompiler that hangs on every function cannot keep the build busy for hours (review 2026-12-23)
                if any(b.endswith('time limit') for b in incomplete(log_path)):
                    stop_run(p, log_path)
                    stopped = True
                    break
            elif time.time() - last > EXIT_SECONDS and finished(log_path, '-readOnly' in cmd):
                stop_run(p, log_path)
                stopped = True
                print("ghidra: %s finished but did not exit; stopped after %.0f s" % (os.path.basename(log_path), time.time() - last), flush=True)
                break
            elif time.time() - last > stall:
                stop_run(p, log_path)
                print("Ghidra made no progress for %d minutes and was stopped. See log: %s" % (stall // 60, log_path))
                sys.exit(1)
    # the watchdog's margin: the longest quiet stretch of this step (DM: STALL_SECONDS >= 2x the slowest machine's)
    print("ghidra: %s longest log gap %.0f s" % (os.path.basename(log_path), max(gap, time.time() - last)), flush=True)
    if p.returncode != 0 and not stopped:
        text = open(log_path, encoding='utf-8', errors='replace').read()
        print(f"Error running Ghidra (exit {p.returncode}). See log: {log_path}")
        if 'cannot find the path' in text or 'Press any key' in text:
            print("Ghidra could not use a path of the data folder: " + os.path.abspath(log_path))
        sys.exit(1)
    bad = incomplete(log_path)
    if bad:
        print('decompile incomplete: %d functions in %s: %s' % (len(bad), os.path.basename(log_path), ', '.join(bad[:8])), flush=True)
        # only a time limit is helped by more time; an error or exception comes back the same
        sys.exit(INCOMPLETE if all(b.endswith('time limit') for b in bad) else 1)
if __name__ == '__main__':
    main()
