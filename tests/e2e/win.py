"""What the tests need from Windows itself. Only imported there."""
import _winapi, ctypes, os, subprocess, sys, threading
from ctypes import wintypes as w
from pathlib import Path

ntdll, kernel = ctypes.WinDLL('ntdll'), ctypes.WinDLL('kernel32', use_last_error=True)
kernel.OpenProcess.restype = w.HANDLE
kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
kernel.CloseHandle.argtypes = [w.HANDLE]
kernel.ReadProcessMemory.argtypes = [w.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p]
kernel.GetExitCodeProcess.argtypes = [w.HANDLE, ctypes.POINTER(w.DWORD)]
kernel.K32EnumProcesses.argtypes = [ctypes.c_void_p, w.DWORD, ctypes.POINTER(w.DWORD)]
ntdll.NtQueryInformationProcess.argtypes = [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.ULONG, ctypes.c_void_p]
LIMITED, READ = 0x1000, 0x0410
# All of this runs without a console of its own.
QUIET = subprocess.CREATE_NO_WINDOW


def pids():
    all_, got = (w.DWORD * 16384)(), w.DWORD()
    kernel.K32EnumProcesses(all_, ctypes.sizeof(all_), ctypes.byref(got))
    return [p for p in all_[:got.value // 4] if p]


def alive(pid):
    h = kernel.OpenProcess(LIMITED, False, pid)
    if not h:
        return False
    try:
        code = w.DWORD()
        return bool(kernel.GetExitCodeProcess(h, ctypes.byref(code))) and code.value == 259
    finally:
        kernel.CloseHandle(h)


def about(pid):
    """The folder, command line and variables a process was started with, as `/proc` has them on Linux. None when it cannot be read."""
    h = kernel.OpenProcess(READ, False, pid)
    if not h:
        return None
    try:
        def read(at, size):
            buf = ctypes.create_string_buffer(size)
            return buf.raw if kernel.ReadProcessMemory(h, at, buf, size, None) else None
        number = lambda at: int.from_bytes(read(at, 8) or b'', 'little')
        def text(at):
            size = int.from_bytes((read(at, 2) or b''), 'little')
            return (read(number(at + 8), size) or b'').decode('utf-16-le', 'replace') if size else ''
        basic = (ctypes.c_void_p * 6)()
        if ntdll.NtQueryInformationProcess(h, 0, basic, ctypes.sizeof(basic), None) or not basic[1]:
            return None
        # RTL_USER_PROCESS_PARAMETERS of 64-bit Windows.
        p = number(basic[1] + 0x20)
        if not p:
            return None
        size = min(number(p + 0x3f0), 1 << 20)
        env = (read(number(p + 0x80), size) or b'').decode('utf-16-le', 'replace').split('\0') if size else []
        return text(p + 0x38), text(p + 0x70), env
    finally:
        kernel.CloseHandle(h)


def junction(link, to):
    """A link to a folder that anyone may make. The other kind needs an administrator."""
    _winapi.CreateJunction(str(to), str(link))


class Pipe:
    """The test pipe of a window, as one file. Reading from it cannot be given a time, so whoever is too slow is ended."""

    def __init__(self, name, process, seconds=40):
        self.f, self.process, self.seconds = open(name, 'r+b', buffering=0), process, seconds
        self.rest = b''

    def write(self, text):
        data = text.encode()
        while data:
            data = data[self.f.write(data):]

    def flush(self):
        pass

    def readline(self):
        late = threading.Timer(self.seconds, self.process.kill)
        late.start()
        try:
            while b'\n' not in self.rest:
                got = self.f.read(65536)
                if not got:
                    return ''
                self.rest += got
        except OSError:
            return ''
        finally:
            late.cancel()
        line, self.rest = self.rest.split(b'\n', 1)
        return line.decode()

    def close(self):
        self.f.close()


SH = next((p for p in (Path(os.environ.get('ProgramFiles', r'C:\Program Files')) / 'Git/bin/sh.exe',) if p.is_file()), None)


def launcher(path):
    """`name.exe`, which hands its arguments to the script `name` beside it. Windows brings the compiler."""
    code = path.with_name(path.name + '.cs')
    code.write_text("""using System; using System.Diagnostics; using System.Linq;
class P { static int Main(string[] a) {
  var me = Process.GetCurrentProcess().MainModule.FileName;
  var i = new ProcessStartInfo(@"%s", string.Join(" ", new[] { me.Substring(0, me.Length - 4) }.Concat(a).Select(x => "\\"" + x.Replace("\\"", "\\\\\\"") + "\\""))) { UseShellExecute = false };
  var p = Process.Start(i); p.WaitForExit(); return p.ExitCode;
} }
""" % SH)
    csc = Path(os.environ['SystemRoot']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    subprocess.run([str(csc), '/nologo', f'/out:{path}.exe', str(code)], check=True, capture_output=True, creationflags=QUIET)
    code.unlink()


def lines_as_they_are():
    """`write_text` would end lines as Windows does, and Git and npm would see other files than on Linux. `read_text`
    would hide how they end, and writing back what was read would give another file, which Git counts as changed."""
    Path.read_text = lambda self, encoding=None, errors=None, newline=None: self.read_bytes().decode(encoding or 'utf-8', errors or 'strict')
    was = Path.write_text
    Path.write_text = lambda self, data, encoding=None, errors=None, newline='\n': was(self, data, encoding or 'utf-8', errors, newline)
    if not sys.flags.utf8_mode:
        sys.exit('Start it as python -X utf8')
