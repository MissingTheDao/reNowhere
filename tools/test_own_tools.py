"""unit tests of tools/own_tools.py (the player's own tool folders); fake programs, no real tool is run.
Run: python3 tools/test_own_tools.py. Drafted by the local model from a spec; expected values and the test order
fixed in review."""
import os
import subprocess
import sys
import tempfile
import shutil
import unittest

# Add the directory containing own_tools.py to the path
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import own_tools

PINS = {'ghidra': '12.2', 'java': '25.0.5.1', 'rust': '1.100.0', 'python': '3.13.17', 'cmake': '4.5.1',
        'llvm-mingw': '20261117', 'host': 'x86_64-unknown-linux-gnu'}

class FakeRun:
    def __init__(self):
        self.commands = []
        self.return_values = {
            'ghidra': {'cmd': 'ghidra', 'returncode': 0, 'stdout': '', 'stderr': ''},
            'java': {'cmd': 'java', 'returncode': 0, 'stdout': '', 'stderr': ''},
            'rustc': {'cmd': 'rustc', 'returncode': 0, 'stdout': 'rustc 1.100.0 (abc 2026-11-01)\nbinary: rustc\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\n', 'stderr': ''},
            'cargo': {'cmd': 'cargo', 'returncode': 0, 'stdout': 'cargo 1.100.0', 'stderr': ''},
            'python': {'cmd': 'python', 'returncode': 0, 'stdout': 'Python 3.13.17', 'stderr': ''},
            'cmake': {'cmd': 'cmake', 'returncode': 0, 'stdout': 'cmake version 4.5.1\n\nCMake suite...', 'stderr': ''},
            'clang': {'cmd': 'clang', 'returncode': 0, 'stdout': 'clang version 21.1.6 (https://github.com/llvm/llvm-project ...)', 'stderr': ''},
        }

    def __call__(self, cmd, **kwargs):
        self.commands.append(cmd)
        basename = os.path.basename(cmd[0])
        if basename.endswith('.exe'):
            basename = basename[:-4]
        if basename.startswith('x86_64-w64-mingw32-'):
            basename = basename[len('x86_64-w64-mingw32-'):]
        v = self.return_values.get(basename)
        if v is None or v.get('raise'):
            raise OSError('no exec')
        return subprocess.CompletedProcess(cmd, v['returncode'], v['stdout'], v['stderr'])

class TestOwnTools(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.temp_dir)

    def test_parse(self):
        # CLI pair and env var for different tools both returned, paths absolute.
        cli = ['ghidra=/a/b', 'java=/c/d']
        environ = {}
        result = own_tools.parse(cli, environ, 'linux')
        self.assertEqual(result['ghidra'], os.path.abspath('/a/b'))
        self.assertEqual(result['java'], os.path.abspath('/c/d'))

        # CLI wins over env for the same tool.
        cli = ['ghidra=/a/b']
        environ = {'RENOWHERE_TOOL_GHIDRA': '/c/d'}
        result = own_tools.parse(cli, environ, 'linux')
        self.assertEqual(result['ghidra'], os.path.abspath('/a/b'))

        # empty / whitespace env value ignored.
        cli = []
        environ = {'RENOWHERE_TOOL_GHIDRA': '   '}
        result = own_tools.parse(cli, environ, 'linux')
        self.assertEqual(result, {})

        # quoted folder `ghidra="/a b"` -> '/a b'
        cli = ['ghidra="/a b"']
        environ = {}
        result = own_tools.parse(cli, environ, 'linux')
        self.assertEqual(result['ghidra'], os.path.abspath('/a b'))

        # ValueError messages: no '='
        with self.assertRaises(ValueError) as cm:
            own_tools.parse(['ghidra'], {}, 'linux')
        self.assertIn("expects NAME=FOLDER", str(cm.exception))

        # unknown name 'foo'
        with self.assertRaises(ValueError) as cm:
            own_tools.parse(['foo=/a'], {}, 'linux')
        self.assertIn("unknown tool 'foo'", str(cm.exception))

        # 'cmake' on linux
        with self.assertRaises(ValueError) as cm:
            own_tools.parse(['cmake=/a'], {}, 'linux')
        self.assertIn("not used on linux", str(cm.exception))

        # empty folder 'ghidra='
        with self.assertRaises(ValueError) as cm:
            own_tools.parse(['ghidra='], {}, 'linux')
        self.assertIn("needs a folder", str(cm.exception))

        # env var of another tool than the CLI one; env_name
        result = own_tools.parse(['ghidra=/a/b'], {'RENOWHERE_TOOL_JAVA': '/j'}, 'linux')
        self.assertEqual(result, {'ghidra': os.path.abspath('/a/b'), 'java': os.path.abspath('/j')})
        self.assertEqual(own_tools.env_name('llvm-mingw'), 'RENOWHERE_TOOL_LLVM_MINGW')

        # 'cmake' on windows is accepted.
        result = own_tools.parse(['cmake=/a'], {}, 'windows')
        self.assertEqual(result['cmake'], os.path.abspath('/a'))

    def test_check_ghidra_linux(self):
        # folder with Ghidra/application.properties containing "application.version=12.2" and support/analyzeHeadless -> ok,
        fake_run = FakeRun()
        ghidra_dir = os.path.join(self.temp_dir, 'ghidra')
        os.makedirs(os.path.join(ghidra_dir, 'Ghidra'))
        with open(os.path.join(ghidra_dir, 'Ghidra', 'application.properties'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('application.version=12.2')
        os.makedirs(os.path.join(ghidra_dir, 'support'))
        with open(os.path.join(ghidra_dir, 'support', 'analyzeHeadless'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        result = own_tools.check('ghidra', ghidra_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'ok')
        self.assertEqual(result.version, '12.2')
        self.assertEqual(result.root, ghidra_dir)
        self.assertEqual(fake_run.commands, [])

        # the parent folder holding just that one folder -> the inner folder
        result = own_tools.check('ghidra', self.temp_dir, PINS, 'linux', fake_run)
        self.assertEqual((result.status, result.root), ('ok', ghidra_dir))

        # a property 'application.version.extra=9' line before the real one is not taken as the version.
        with open(os.path.join(ghidra_dir, 'Ghidra', 'application.properties'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('application.version.extra=9\napplication.version=12.2')
        result = own_tools.check('ghidra', ghidra_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.version, '12.2')

        # version 12.1 -> warn
        with open(os.path.join(ghidra_dir, 'Ghidra', 'application.properties'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('application.version=12.1')
        result = own_tools.check('ghidra', ghidra_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'warn')
        self.assertIn('12.1', result.text)
        self.assertIn('12.2', result.text)
        self.assertIn('decomp.sha256', result.text)

        # missing analyzeHeadless -> error
        os.remove(os.path.join(ghidra_dir, 'support', 'analyzeHeadless'))
        result = own_tools.check('ghidra', ghidra_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('analyzeHeadless missing', result.text)

        # not existing folder -> error
        result = own_tools.check('ghidra', '/nonexistent', PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('folder not found', result.text)

    def test_check_java(self):
        # folder with bin/java and release file `JAVA_VERSION="25.0.5.1"` -> ok without calling run
        fake_run = FakeRun()
        java_dir = os.path.join(self.temp_dir, 'jdk-linux')
        os.makedirs(os.path.join(java_dir, 'bin'))
        with open(os.path.join(java_dir, 'bin', 'java'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        with open(os.path.join(java_dir, 'release'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('JAVA_VERSION="25.0.5.1"')
        result = own_tools.check('java', java_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'ok')
        self.assertEqual(result.version, '25.0.5.1')
        self.assertEqual(result.root, java_dir)
        self.assertEqual(fake_run.commands, [], 'the release file is enough')

        # picking its bin folder -> the JDK folder
        result = own_tools.check('java', os.path.join(java_dir, 'bin'), PINS, 'linux', fake_run)
        self.assertEqual((result.status, result.root), ('ok', java_dir))

        # no release file: fake java -version stderr 'openjdk version "26.0.1" 2027-03-17' -> warn
        os.remove(os.path.join(java_dir, 'release'))
        fake_run.return_values['java'] = {'cmd': 'java', 'returncode': 0, 'stdout': '', 'stderr': 'openjdk version "26.0.1" 2027-03-17'}
        result = own_tools.check('java', java_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'warn')
        self.assertEqual(result.version, '26.0.1')

        # release JAVA_VERSION="21.0.2" -> error containing 'too old'
        with open(os.path.join(java_dir, 'release'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('JAVA_VERSION="21.0.2"')
        result = own_tools.check('java', java_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('too old', result.text)

        # release JAVA_VERSION="1.8.0_392" -> error (major 8)
        with open(os.path.join(java_dir, 'release'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('JAVA_VERSION="1.8.0_392"')
        result = own_tools.check('java', java_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('too old', result.text)

    def test_check_rust(self):
        # folder with bin/rustc, bin/cargo, lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-objdump; fake rustc -vV stdout
        fake_run = FakeRun()
        rust_dir = os.path.join(self.temp_dir, 'rustup-linux')
        os.makedirs(os.path.join(rust_dir, 'bin'))
        os.makedirs(os.path.join(rust_dir, 'lib', 'rustlib', 'x86_64-unknown-linux-gnu', 'bin'))
        with open(os.path.join(rust_dir, 'bin', 'rustc'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        with open(os.path.join(rust_dir, 'bin', 'cargo'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        with open(os.path.join(rust_dir, 'lib', 'rustlib', 'x86_64-unknown-linux-gnu', 'bin', 'llvm-objdump'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        result = own_tools.check('rust', rust_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'ok')
        self.assertEqual(result.version, '1.100.0')
        self.assertEqual(result.text, '')

        # same without llvm-objdump -> warn
        os.remove(os.path.join(rust_dir, 'lib', 'rustlib', 'x86_64-unknown-linux-gnu', 'bin', 'llvm-objdump'))
        result = own_tools.check('rust', rust_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'warn')
        self.assertIn('llvm-tools', result.text)

        # release 1.101.0 -> warn
        fake_run.return_values['rustc'] = {'cmd': 'rustc', 'returncode': 0, 'stdout': 'rustc 1.101.0 (abc 2026-11-01)\nbinary: rustc\nhost: x86_64-unknown-linux-gnu\nrelease: 1.101.0\n', 'stderr': ''}
        result = own_tools.check('rust', rust_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'warn')
        self.assertIn('1.101.0', result.text)
        self.assertIn('1.100.0', result.text)

        # host x86_64-pc-windows-msvc -> error
        fake_run.return_values['rustc'] = {'cmd': 'rustc', 'returncode': 0, 'stdout': 'rustc 1.100.0 (abc 2026-11-01)\nbinary: rustc\nhost: x86_64-pc-windows-msvc\nrelease: 1.100.0\n', 'stderr': ''}
        result = own_tools.check('rust', rust_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('x86_64-pc-windows-msvc', result.text)

        # cargo -V returncode 1 with stderr 'boom' -> error containing 'boom'
        fake_run.return_values['rustc'] = {'returncode': 0, 'stdout': 'host: x86_64-unknown-linux-gnu\nrelease: 1.100.0\n', 'stderr': ''}
        fake_run.return_values['cargo'] = {'cmd': 'cargo', 'returncode': 1, 'stdout': '', 'stderr': 'boom'}
        result = own_tools.check('rust', rust_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('boom', result.text)

        # fake run raising OSError('no exec') for rustc -> error
        fake_run.return_values['rustc'] = {'raise': True}
        result = own_tools.check('rust', rust_dir, PINS, 'linux', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('no exec', result.text)

    def test_check_windows_tools(self):
        # python on windows: python.exe, fake '--version' stdout 'Python 3.13.17' -> ok
        fake_run = FakeRun()
        python_dir = os.path.join(self.temp_dir, 'python-windows')
        os.makedirs(python_dir)
        with open(os.path.join(python_dir, 'python.exe'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        fake_run.return_values['python'] = {'cmd': 'python', 'returncode': 0, 'stdout': 'Python 3.13.17', 'stderr': ''}
        result = own_tools.check('python', python_dir, PINS, 'windows', fake_run)
        self.assertEqual(result.status, 'ok')
        self.assertEqual(result.version, '3.13.17')

        # real output ends with a line break (N150: "3.13.17" warned against the pinned 3.13.17); CRLF too
        for out in ('Python 3.13.17\n', 'Python 3.13.17\r\n'):
            fake_run.return_values['python'] = {'returncode': 0, 'stdout': out, 'stderr': ''}
            result = own_tools.check('python', python_dir, PINS, 'windows', fake_run)
            self.assertEqual((result.status, result.version), ('ok', '3.13.17'), repr(out))

        # python 'Python 3.8.10' -> error
        fake_run.return_values['python'] = {'cmd': 'python', 'returncode': 0, 'stdout': 'Python 3.8.10', 'stderr': ''}
        result = own_tools.check('python', python_dir, PINS, 'windows', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('too old', result.text)

        # python 'Python 3.14.1' -> warn
        fake_run.return_values['python'] = {'cmd': 'python', 'returncode': 0, 'stdout': 'Python 3.14.1', 'stderr': ''}
        result = own_tools.check('python', python_dir, PINS, 'windows', fake_run)
        self.assertEqual(result.status, 'warn')

        # cmake: bin/cmake.exe, stdout 'cmake version 4.5.1\n\nCMake suite...' -> ok
        cmake_dir = os.path.join(self.temp_dir, 'cmake-windows')
        os.makedirs(os.path.join(cmake_dir, 'bin'))
        with open(os.path.join(cmake_dir, 'bin', 'cmake.exe'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        fake_run.return_values['cmake'] = {'cmd': 'cmake', 'returncode': 0, 'stdout': 'cmake version 4.5.1\n\nCMake suite...', 'stderr': ''}
        result = own_tools.check('cmake', cmake_dir, PINS, 'windows', fake_run)
        self.assertEqual(result.status, 'ok')
        self.assertEqual(result.version, '4.5.1')

        # cmake '4.4.0' -> warn
        fake_run.return_values['cmake'] = {'cmd': 'cmake', 'returncode': 0, 'stdout': 'cmake version 4.4.0\n\nCMake suite...', 'stderr': ''}
        result = own_tools.check('cmake', cmake_dir, PINS, 'windows', fake_run)
        self.assertEqual(result.status, 'warn')
        self.assertIn('4.4.0', result.text)

        # llvm-mingw: bin/x86_64-w64-mingw32-clang.exe, stdout 'clang version 21.1.6 (https://github.com/llvm/llvm-project ...)'
        llvm_dir = os.path.join(self.temp_dir, 'llvm-mingw')
        os.makedirs(os.path.join(llvm_dir, 'bin'))
        with open(os.path.join(llvm_dir, 'bin', 'x86_64-w64-mingw32-clang.exe'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        fake_run.return_values['clang'] = {'cmd': 'clang', 'returncode': 0, 'stdout': 'clang version 21.1.6 (https://github.com/llvm/llvm-project ...)', 'stderr': ''}
        result = own_tools.check('llvm-mingw', llvm_dir, PINS, 'windows', fake_run)
        self.assertEqual(result.status, 'ok')
        self.assertEqual(result.version, '21.1.6')
        self.assertIn('20261117', result.text)

        # ghidra on windows needs support/analyzeHeadless.bat (with only analyzeHeadless without .bat -> error).
        ghidra_dir = os.path.join(self.temp_dir, 'ghidra')
        os.makedirs(os.path.join(ghidra_dir, 'Ghidra'))
        with open(os.path.join(ghidra_dir, 'Ghidra', 'application.properties'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('application.version=12.2')
        os.makedirs(os.path.join(ghidra_dir, 'support'))
        with open(os.path.join(ghidra_dir, 'support', 'analyzeHeadless'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        fake_run = FakeRun()
        result = own_tools.check('ghidra', ghidra_dir, PINS, 'windows', fake_run)
        self.assertEqual(result.status, 'error')
        self.assertIn('analyzeHeadless.bat missing', result.text)

    def test_result_line(self):
        result = own_tools.Result('rust', '/p', 'warn', '1.2 x', 'a\nb', '/r')
        self.assertEqual(result.line(), 'TOOL rust warn 1.2_x a b')

    def test_check_all(self):
        # returns results in names_for order (own given as {'rust':..., 'ghidra':...} -> ghidra first) and only for given names.
        fake_run = FakeRun()
        rust_dir = os.path.join(self.temp_dir, 'rustup-linux')
        os.makedirs(os.path.join(rust_dir, 'bin'))
        with open(os.path.join(rust_dir, 'bin', 'rustc'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        with open(os.path.join(rust_dir, 'bin', 'cargo'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        ghidra_dir = os.path.join(self.temp_dir, 'ghidra')
        os.makedirs(os.path.join(ghidra_dir, 'Ghidra'))
        with open(os.path.join(ghidra_dir, 'Ghidra', 'application.properties'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('application.version=12.2')
        os.makedirs(os.path.join(ghidra_dir, 'support'))
        with open(os.path.join(ghidra_dir, 'support', 'analyzeHeadless'), 'w', newline='\n', encoding='utf-8') as f:
            f.write('')
        own = {'rust': rust_dir, 'ghidra': ghidra_dir}
        result = own_tools.check_all(own, PINS, 'linux', fake_run)
        self.assertEqual(len(result), 2)
        self.assertEqual(result[0].name, 'ghidra')
        self.assertEqual(result[1].name, 'rust')

if __name__ == '__main__':
    unittest.main()
