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
import argparse

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--ghidra', required=True)
    parser.add_argument('--exe', required=True)
    parser.add_argument('--work', default='../decomp')
    parser.add_argument('--keep-project', action='store_true')
    parser.add_argument('--write-manifest', nargs=2, metavar=('PATHS', 'OUT'),
                        help='developer: write the decompile manifest of the paths listed in PATHS (one per line; dir/ = its .c names)')
    args = parser.parse_args()

    ghidra_dir = args.ghidra
    exe_path = args.exe
    work_dir = os.path.abspath(args.work) if os.path.isabs(args.work) else args.work
    exe_path = os.path.abspath(exe_path)
    keep_project = args.keep_project

    # Change to port4 directory
    port4_dir = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    os.chdir(port4_dir)
    work_dir = os.path.abspath(work_dir)
    headless = os.path.join(ghidra_dir, 'support', 'analyzeHeadless.bat' if os.name == 'nt' else 'analyzeHeadless')

    # Step 1: Hash check
    print('decompile: 1/9 exe hash', flush=True)
    expected_hash = None
    with open('tools/ghidra/bugs.exe.sha256', 'r') as f:
        expected_hash = f.read().strip()[:64]
    actual_hash = hashlib.sha256(open(exe_path, 'rb').read()).hexdigest()
    if actual_hash != expected_hash:
        print(f"unsupported bugs.exe (sha256 {actual_hash}); this build needs the US v1.6 executable")
        sys.exit(2)

    # Step 2: Fresh layout
    print('decompile: 2/9 fresh work dir', flush=True)
    for d in [f'{work_dir}/dec2', f'{work_dir}/dec3', f'{work_dir}/dec5', f'{work_dir}/dec2n', f'{work_dir}/dec3n',
              f'{work_dir}/dec5n', f'{work_dir}/proj']:
        if os.path.exists(d):
            shutil.rmtree(d)
    os.makedirs(f'{work_dir}/proj', exist_ok=True)
    shutil.copy(exe_path, f'{work_dir}/proj/bugs.exe')
    proj, link_dir = project_location(f'{work_dir}/proj')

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
        # the listing facts Ghidra's analysis does not settle the same way on every run (tools/ghidra/pins.txt)
        '-postScript',
        'ApplyPins.java',
        os.path.abspath('tools/ghidra/pins.txt'),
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
        os.path.abspath('tools/ghidra/dec3_fns.txt'),
        os.path.abspath(f'{work_dir}/dec3'),
        os.path.abspath('tools/ghidra/dec3_commit.txt'),
        os.path.abspath('tools/ghidra/render_sigs.txt'),
        os.path.abspath('tools/ghidra/com_fns.txt'),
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
        os.path.abspath('tools/ghidra/dec5_fns.txt'),
        os.path.abspath(f'{work_dir}/dec5'),
        os.path.abspath('tools/ghidra/loader_commit.txt'),
        os.path.abspath('tools/ghidra/loader_sigs.txt'),
        os.path.abspath('tools/ghidra/com_fns.txt'),
        os.path.abspath(f'{work_dir}/globaltypes_loader.tsv'),
        os.path.abspath(f'{work_dir}/dec5n')
    ]
    log_path = f'{work_dir}/ghidra_5.log'
    run_with_log(cmd, log_path)

    # Step 5b: the functions with x87 compares again with the NaN terms kept (c2rs reads their NaN results there)
    print('decompile: 5/9 NaN compares', flush=True)
    cmd = [headless, proj, 'game', '-process', 'bugs.exe', '-readOnly', '-noanalysis',
           '-scriptPath', os.path.abspath('tools/ghidra'), '-postScript', 'NanDecomp.java',
           os.path.abspath('tools/ghidra/nan_fns.txt'), os.path.abspath(f'{work_dir}/dec2n')]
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
           os.path.abspath('tools/ghidra/globaltypes_fns.txt'), os.path.abspath(f'{work_dir}/globaltypes.tsv')]
    run_with_log(cmd, f'{work_dir}/ghidra_7.log')
    # plus, for the functions in globaltypes_render.txt, their types in the render re-decompile's state (step 4)
    render_fns = {l.strip() for l in open('tools/ghidra/globaltypes_render.txt') if l.strip() and not l.startswith('#')}
    with open(f'{work_dir}/globaltypes.tsv', 'a', newline='\n') as out:
        for row in open(f'{work_dir}/globaltypes_render.tsv'):
            if row.split('\t', 1)[0] in render_fns:
                out.write(row)
    os.makedirs(f'{work_dir}/scripts', exist_ok=True)
    shutil.copy('tools/ghidra/gl_protos.txt', f'{work_dir}/scripts/gl_protos.txt')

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
        shutil.rmtree(link_dir)   # the link folder only (rmtree does not follow the symlink inside)
    if not keep_project:
        shutil.rmtree(f'{work_dir}/proj')

    # the decompile manifest (tools/ghidra/decomp.sha256) is a diagnostic: the generated sources are the check
    # (tools/ghidra/gen.sha256, build_game.py), and gen absorbs known per-machine variants of its inputs (Windows:
    # 0x41da00's stack frame, globaltypes row order; 2026-12-01). The build logs which manifest rows differed per attempt.
    if args.write_manifest:
        paths = [l.strip() for l in open(args.write_manifest[0]) if l.strip()]
        with open(args.write_manifest[1], 'w', newline='\n') as f:
            f.write(''.join('%s  %s\n' % (manifest_hash(work_dir, p), p) for p in paths))
        print('decompile manifest: %d entries' % len(paths))
        return
    ref = 'tools/ghidra/decomp.sha256'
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

def run_with_log(cmd, log_path):
    env = os.environ.copy()
    if 'GHIDRA_HEADLESS_MAXMEM' not in env:
        env['GHIDRA_HEADLESS_MAXMEM'] = '4G'
    with open(log_path, 'w') as log:
        try:
            subprocess.run(cmd, check=True, stdout=log, stderr=log, env=env)
        except subprocess.CalledProcessError as e:
            print(f"Error running command: {' '.join(cmd)}")
            print(f"See log: {log_path}")
            sys.exit(1)

if __name__ == '__main__':
    main()
