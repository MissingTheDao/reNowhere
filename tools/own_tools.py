"""own_tools.py: the player's own tool folders for tools/build_game.py (0.2.5, "use my own tools"): `--tool NAME=DIR`
or RENOWHERE_TOOL_<NAME>=DIR instead of the pinned download. parse() reads them, check() validates one folder and reads
its version (compared with the pin: a different version is allowed with a warning).
Drafted by the local model from a spec; review fixes: the line continuation of the Rust warning, the Java 1.x major
version, unknown vs. other-OS tool names, the property key match, analyzeHeadless.bat, a picked file instead of a folder."""

import os
import subprocess
import re
from dataclasses import dataclass
from typing import Dict, List, Callable, Any, Optional

LOGICAL = {
    'ghidra':     {'linux': 'ghidra',       'windows': 'ghidra'},
    'java':       {'linux': 'jdk-linux',    'windows': 'jdk-windows'},
    'rust':       {'linux': 'rustup-linux', 'windows': 'rustup-windows'},
    'linker':     {'linux': 'zig-linux'},
    'python':     {'windows': 'python-windows'},
    'llvm-mingw': {'windows': 'llvm-mingw'},
    'cmake':      {'windows': 'cmake-windows'},
}

def env_name(name: str) -> str:
    return 'RENOWHERE_TOOL_' + name.upper().replace('-', '_')

def names_for(os_name: str) -> List[str]:
    return [n for n in LOGICAL if os_name in LOGICAL[n]]

@dataclass
class Result:
    name: str
    path: str
    status: str
    version: str
    text: str
    root: Optional[str]

    def line(self) -> str:
        return 'TOOL %s %s %s %s' % (
            self.name,
            self.status,
            self.version.replace(' ', '_'),
            self.text.replace('\n', ' ')
        )

def _find(path: str, test: Callable[[str], bool]) -> Optional[str]:
    if test(path):
        return path
    try:
        entries = os.listdir(path)
    except OSError:
        entries = []
    if len(entries) == 1 and os.path.isdir(os.path.join(path, entries[0])):
        subfolder = os.path.join(path, entries[0])
        if test(subfolder):
            return subfolder
    parent = os.path.dirname(path)
    if test(parent):
        return parent
    return None

def cc_in(folder: str) -> Optional[str]:
    """the C compiler of a folder (itself or its bin): cc, gcc or clang"""
    for sub in ('', 'bin'):
        for n in ('cc', 'gcc', 'clang'):
            p = os.path.join(folder, sub, n)
            if os.path.isfile(p):
                return p
    return None

def parse(cli: List[str], environ: Dict[str, str], os_name: str) -> Dict[str, str]:
    result = {}
    known_names = names_for(os_name)
    for entry in cli or []:
        if '=' not in entry:
            raise ValueError(f"--tool expects NAME=FOLDER, got '{entry}'")
        name, path = entry.split('=', 1)
        name = name.strip()
        if name not in LOGICAL:
            raise ValueError(f"unknown tool '{name}' (known: {', '.join(known_names)})")
        if os_name not in LOGICAL[name]:
            raise ValueError(f"tool '{name}' is not used on {os_name}")
        path = path.strip()
        if len(path) >= 2 and path.startswith('"') and path.endswith('"'):
            path = path[1:-1].strip()
        if not path:
            raise ValueError(f"--tool {name}= needs a folder")
        result[name] = os.path.abspath(os.path.expanduser(path))
    for name in known_names:
        env_var = env_name(name)
        if env_var in environ:
            value = environ[env_var].strip()
            if len(value) >= 2 and value.startswith('"') and value.endswith('"'):
                value = value[1:-1].strip()
            if value:
                if name in result:
                    continue
                result[name] = os.path.abspath(os.path.expanduser(value))
    return result

def check(name: str, path: str, pins: Dict[str, str], os_name: str, run: Callable = subprocess.run) -> Result:
    exe = '.exe' if os_name == 'windows' else ''
    try:
        if not os.path.exists(path):
            return Result(name, path, 'error', '?', f"folder not found: {path}", None)
    except OSError:
        return Result(name, path, 'error', '?', "folder not found", None)

    if name == 'ghidra':
        root = _find(path, lambda d: os.path.isfile(os.path.join(d, 'Ghidra', 'application.properties')))
        if not root:
            return Result(name, path, 'error', '?', "not a Ghidra folder (Ghidra/application.properties missing)", None)
        headless = 'analyzeHeadless' + ('.bat' if os_name == 'windows' else '')
        if not os.path.isfile(os.path.join(root, 'support', headless)):
            return Result(name, path, 'error', '?', f"{headless} missing in {os.path.join(root, 'support')}", None)
        try:
            with open(os.path.join(root, 'Ghidra', 'application.properties'), 'r', encoding='utf-8', errors='replace') as f:
                lines = f.readlines()
            version = None
            for line in lines:
                key, eq, val = line.partition('=')
                if eq and key.strip() == 'application.version' and val.strip():
                    version = val.strip()
                    break
            if not version:
                return Result(name, path, 'error', '?', "Ghidra version not found in application.properties", None)
        except Exception:
            return Result(name, path, 'error', '?', "Ghidra version not found in application.properties", None)
        if version == pins['ghidra']:
            return Result(name, path, 'ok', version, '', root)
        else:
            return Result(name, path, 'warn', version, 
                          f"Ghidra {version} instead of the pinned {pins['ghidra']}: allowed, but it may decompile differently; "
                          "the build compares the decompile with the release's manifest (tools/ghidra/decomp.sha256) "
                          "and stops with a message if it differs.", root)

    elif name == 'java':
        root = _find(path, lambda d: os.path.isfile(os.path.join(d, 'bin', f'java{exe}')))
        if not root:
            return Result(name, path, 'error', '?', f"no bin/java{exe} in {path}", None)
        release_file = os.path.join(root, 'release')
        version = None
        try:
            with open(release_file, 'r', encoding='utf-8', errors='replace') as f:
                for line in f:
                    if line.startswith('JAVA_VERSION='):
                        version = line.split('=', 1)[1].strip().strip('"')
                        break
        except Exception:
            pass
        if not version:
            try:
                result = run([os.path.join(root, 'bin', f'java{exe}'), '-version'], capture_output=True, text=True, timeout=60)
                stderr = result.stderr
                stdout = result.stdout
                match = re.search(r'version "([^"]+)"', stderr + stdout)
                if match:
                    version = match.group(1)
                else:
                    return Result(name, path, 'error', '?', "cannot read the Java version", None)
            except Exception as e:
                return Result(name, path, 'error', '?', f"cannot run java: {str(e)}", None)
        major = 0
        m = re.match(r'(\d+)(?:\.(\d+))?', version)
        if m:
            major = int(m.group(1))
            if major == 1 and m.group(2):   # 1.8.0_392 = Java 8
                major = int(m.group(2))
        if major < 25:
            return Result(name, path, 'error', version, f"Java {version} is too old: Ghidra 12.2 needs Java 25 or newer", None)
        if version == pins['java']:
            return Result(name, path, 'ok', version, '', root)
        else:
            return Result(name, path, 'warn', version, 
                          f"Java {version} instead of the pinned {pins['java']}: allowed; Ghidra may decompile differently, "
                          "which the build detects (tools/ghidra/decomp.sha256).", root)

    elif name == 'rust':
        root = _find(path, lambda d: os.path.isfile(os.path.join(d, 'bin', f'rustc{exe}')) and
                            os.path.isfile(os.path.join(d, 'bin', f'cargo{exe}')))
        if not root:
            return Result(name, path, 'error', '?', f"no bin/rustc{exe} and bin/cargo{exe} in {path}", None)
        try:
            result = run([os.path.join(root, 'bin', f'rustc{exe}'), '-vV'], capture_output=True, text=True, timeout=60)
            if result.returncode != 0:
                return Result(name, path, 'error', '?', "rustc does not run: " + ((result.stderr or '').strip().splitlines() or ['?'])[0], None)
            lines = result.stdout.split('\n')
            release = None
            host = None
            for line in lines:
                if line.startswith('release:'):
                    release = line.split(' ')[1]
                if line.startswith('host:'):
                    host = line.split(' ')[1]
            if not release:
                return Result(name, path, 'error', '?', "rustc version not found", None)
            if not host:
                return Result(name, path, 'error', '?', "rustc host not found", None)
            if host != pins['host']:
                return Result(name, path, 'error', release, 
                              f"this Rust builds for {host}; the game needs the {pins['host']} toolchain", None)
            result = run([os.path.join(root, 'bin', f'cargo{exe}'), '-V'], capture_output=True, text=True, timeout=60)
            if result.returncode != 0:
                return Result(name, path, 'error', '?', "cargo does not run: " + ((result.stderr or '').strip().splitlines() or ['?'])[0], None)
        except Exception as e:
            return Result(name, path, 'error', '?', f"error running rust tools: {str(e)}", None)
        text = ""
        if release == pins['rust']:
            status = 'ok'
        else:
            status = 'warn'
            text = (f"Rust {release} instead of the pinned {pins['rust']}: allowed, but the build is tested with {pins['rust']}; "
                    "a newer compiler can warn or fail where the pinned one does not.")
        if os_name == 'linux':
            llvm_objdump_path = os.path.join(root, 'lib', 'rustlib', pins['host'], 'bin', 'llvm-objdump')
            if not os.path.isfile(llvm_objdump_path):
                status = 'warn'
                text = (text + " The llvm-tools component is missing; the build uses the system objdump instead.").strip()
        return Result(name, path, status, release, text, root)

    elif name == 'python':
        root = _find(path, lambda d: os.path.isfile(os.path.join(d, f'python{exe}')))
        if not root:
            return Result(name, path, 'error', '?', f"no python{exe} in {path}", None)
        try:
            result = run([os.path.join(root, f'python{exe}'), '--version'], capture_output=True, text=True, timeout=60)
            stdout = result.stdout
            stderr = result.stderr
            match = re.search(r'Python (\S+)', stdout + stderr)   # \S: '[^ ]+' took the line end along (N150: 3.13.17 != 3.13.17)
            if not match:
                return Result(name, path, 'error', '?', "cannot read the Python version", None)
            version = match.group(1)
            ver_tuple = tuple(int(x) for x in version.split('.') if x.isdigit())
            if ver_tuple < (3, 9):
                return Result(name, path, 'error', version, f"Python {version} is too old (3.9 or newer)", None)
        except Exception as e:
            return Result(name, path, 'error', '?', f"error running python: {str(e)}", None)
        if version == pins['python']:
            return Result(name, path, 'ok', version, '', root)
        else:
            return Result(name, path, 'warn', version, 
                          f"Python {version} instead of the pinned {pins['python']}: allowed.", root)

    elif name == 'linker':   # Linux: a Zig folder, or any folder with a C compiler (/usr for the system's)
        root = _find(path, lambda d: os.path.isfile(os.path.join(d, 'zig'))) or _find(path, lambda d: cc_in(d) is not None)
        if not root:
            return Result(name, path, 'error', '?', "no zig, cc, gcc or clang in this folder", None)
        zig = os.path.join(root, 'zig')
        cmd = [zig, 'version'] if os.path.isfile(zig) else [cc_in(root), '--version']
        try:
            r = run(cmd, capture_output=True, text=True, timeout=60)
        except Exception as e:
            return Result(name, path, 'error', '?', f"error running {cmd[0]}: {e}", None)
        first = (r.stdout.strip().split('\n') or [''])[0]
        match = re.search(r'\d+\.\d+[^\s)]*', first)
        if r.returncode != 0 or not match:
            return Result(name, path, 'error', '?', f"{cmd[0]} failed to run", None)
        version = match.group(0)
        if cmd[0] != zig:
            return Result(name, path, 'warn', version,
                          f"{os.path.basename(cmd[0])} links the game instead of the pinned Zig {pins['linker']}: allowed.", root)
        if version == pins['linker']:
            return Result(name, path, 'ok', version, '', root)
        return Result(name, path, 'warn', version, f"Zig {version} instead of the pinned {pins['linker']}: allowed.", root)

    elif name == 'llvm-mingw':
        root = _find(path, lambda d: os.path.isfile(os.path.join(d, 'bin', f'x86_64-w64-mingw32-clang{exe}')))
        if not root:
            return Result(name, path, 'error', '?', f"not an llvm-mingw folder (bin/x86_64-w64-mingw32-clang{exe} missing)", None)
        try:
            result = run([os.path.join(root, 'bin', f'x86_64-w64-mingw32-clang{exe}'), '--version'], capture_output=True, text=True, timeout=60)
            if result.returncode != 0:
                return Result(name, path, 'error', '?', "llvm-mingw failed to run", None)
            version = '?'
            first_line = result.stdout.split('\n')[0]
            match = re.search(r'clang version (\S+)', first_line)
            if match:
                version = match.group(1)
        except Exception as e:
            return Result(name, path, 'error', '?', f"error running llvm-mingw: {str(e)}", None)
        return Result(name, path, 'ok', version, 
                      f"the pinned release is llvm-mingw {pins['llvm-mingw']}; this one is not compared", root)

    elif name == 'cmake':
        root = _find(path, lambda d: os.path.isfile(os.path.join(d, 'bin', f'cmake{exe}')))
        if not root:
            return Result(name, path, 'error', '?', f"no bin/cmake{exe} in {path}", None)
        try:
            result = run([os.path.join(root, 'bin', f'cmake{exe}'), '--version'], capture_output=True, text=True, timeout=60)
            if result.returncode != 0:
                return Result(name, path, 'error', '?', "cmake failed to run", None)
            version = '?'
            first_line = result.stdout.split('\n')[0]
            match = re.search(r'cmake version (\S+)', first_line)
            if match:
                version = match.group(1)
        except Exception as e:
            return Result(name, path, 'error', '?', f"error running cmake: {str(e)}", None)
        if version == pins['cmake']:
            return Result(name, path, 'ok', version, '', root)
        else:
            return Result(name, path, 'warn', version, 
                          f"CMake {version} instead of the pinned {pins['cmake']}: allowed.", root)

    else:
        return Result(name, path, 'error', '?', f"unknown tool '{name}'", None)

def check_all(own: Dict[str, str], pins: Dict[str, str], os_name: str, run: Callable = subprocess.run) -> List[Result]:
    result = []
    for name in names_for(os_name):
        if name in own:
            result.append(check(name, own[name], pins, os_name, run))
    return result
