"""A small npm registry with invented packages, so that no test depends on what is published today."""
import base64, gzip, hashlib, io, json, tarfile, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote

# The version of CVE Lite that UanOps installs.
TRIED = json.loads((Path(__file__).resolve().parents[2] / 'crates/uanops-core/src/tools/cve-lite.lock.json').read_text())['packages']['node_modules/cve-lite-cli']['version']

# `gull` 1.0.0 is vulnerable. `kelp` 1.1.0 no longer has `grow`, which a build may need.
PACKAGES = {
    'gull': {'1.0.0': "exports.cry = () => 'gull 1.0.0'\n", '1.0.1': "exports.cry = () => 'gull 1.0.1'\n"},
    'shoal': {'1.0.0': "exports.swim = () => 'shoal 1.0.0'\n"},
    'kelp': {'1.0.0': "exports.grow = () => 'kelp 1.0.0'\n", '1.1.0': "exports.sway = () => 'kelp 1.1.0'\n"},
    # `shore` takes any version of these.
    'dune': {v: '' for v in ('1.0.0', '1.1.0', '1.2.0', '2.0.0')},
    'cove': {v: '' for v in ('1.0.0', '2.0.0')},
    'shore': {'1.0.0': ''},
    'swell': {v: '' for v in ('1.0.0', '1.0.1')},
    'eddy': {v: '' for v in ('1.0.0', '1.1.0')},
    'spray': {v: '' for v in ('1.0.0', '1.0.1')},
    'squall': {v: '' for v in ('1.0.0', '1.0.1')},
    # In place of CVE Lite: the version that UanOps installs, and one that just came out.
    'cve-lite-cli': {v: f"#!/usr/bin/env node\nconsole.log('{v}')\n" for v in (TRIED, '1.99.0')},
}
BINS = {'cve-lite-cli': {'cve-lite': 'index.js'}}
# What a package brings in: a vulnerable gull, and any kelp 1.
BRINGS = {'shoal': {'gull': '1.0.0', 'kelp': '^1.0.0'}, 'shore': {'dune': '>=1.0.0', 'cove': '>=1.0.0'}}
# Only the newer swell brings something along.
BRINGS[('swell', '1.0.1')] = {'eddy': '^1.0.0'}
# This one takes no older eddy, and squall brings the vulnerable gull.
BRINGS[('spray', '1.0.1')] = {'eddy': '^1.1.0'}
BRINGS[('squall', '1.0.1')] = {'gull': '1.0.0'}


def brings(name, version):
    return BRINGS.get((name, version), BRINGS.get(name, {}))


ADVISORY = {'id': 1, 'url': 'https://github.com/advisories/GHSA-gull-gull-gull', 'title': 'Steals chips', 'severity': 'high',
            'vulnerable_versions': '<1.0.1', 'cwe': [], 'cvss': {'score': 7.5, 'vectorString': None}}


def tarball(name, version, code, script=None):
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode='w') as t:
        for path, text in (('package.json', json.dumps({'name': name, 'version': version, 'main': 'index.js', 'dependencies': brings(name, version), 'bin': BINS.get(name, {})} | ({'scripts': {'postinstall': 'node install.js'}} if script else {}))), ('index.js', code), ('install.js', script or '')):
            info = tarfile.TarInfo(f'package/{path}')
            info.size = len(text)
            t.addfile(info, io.BytesIO(text.encode()))
    return gzip.compress(out.getvalue(), mtime=0)


class Registry:
    def __init__(self):
        self.files = {f'/{n}/-/{n}-{v}.tgz': tarball(n, v, code) for n, all in PACKAGES.items() for v, code in all.items()}
        self.asked, self.broken, self.refused, self.scripts = [], set(), set(), set()
        self.times = {}  # When a version came out, if not long ago.
        self.gates = {}  # A file that waits, by path, until the test lets it go.
        registry = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def answer(self, code, body, kind='application/json'):
                body = body if isinstance(body, bytes) else json.dumps(body).encode()
                try:
                    self.send_response(code)
                    self.send_header('Content-Type', kind)
                    self.send_header('Content-Length', str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                except OSError:
                    pass  # Whoever asked was stopped meanwhile.

            def do_GET(self):
                path = unquote(self.path.split('?')[0])
                registry.asked.append(path)
                if path in registry.refused:
                    return self.answer(401, {'error': 'Unauthorized'})
                if path in registry.files:
                    if gate := registry.gates.get(path):
                        gate.wait(120)
                    return self.answer(500, {}) if path in registry.broken else self.answer(200, registry.files[path], 'application/octet-stream')
                name, _, version = path.strip('/').partition('/')
                about = registry.about(name)
                if about and version:
                    about = about['versions'].get(version)
                self.answer(200 if about else 404, about or {'error': 'Not found'})

            def do_POST(self):
                body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
                if self.headers.get('Content-Encoding') == 'gzip':
                    body = gzip.decompress(body)
                if not self.path.endswith('/security/advisories/bulk'):
                    return self.answer(404, {})
                self.answer(200, {'gull': [ADVISORY]} if '1.0.0' in json.loads(body).get('gull', []) else {})

        self.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.server.daemon_threads = True
        self.url = f'http://127.0.0.1:{self.server.server_port}'
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def about(self, name):
        if name not in PACKAGES:
            return None
        versions = {}
        for v in PACKAGES[name]:
            path = f'/{name}/-/{name}-{v}.tgz'
            sha = base64.b64encode(hashlib.sha512(self.files[path]).digest()).decode()
            versions[v] = {'name': name, 'version': v, 'main': 'index.js', 'dependencies': brings(name, v), 'bin': BINS.get(name, {}), 'dist': {'tarball': self.url + path, 'integrity': f'sha512-{sha}'}}
            if path in self.scripts:
                versions[v] |= {'hasInstallScript': True, 'scripts': {'postinstall': 'node install.js'}}
        return {'name': name, 'dist-tags': {'latest': list(versions)[-1]}, 'versions': versions, 'time': {v: self.times.get((name, v), '2020-01-01T00:00:00.000Z') for v in versions}}

    def scripted(self, name, version, note):
        """Gives a version an install script that writes down in a file each time it runs."""
        path = f'/{name}/-/{name}-{version}.tgz'
        self.files[path] = tarball(name, version, PACKAGES[name][version], f"require('fs').appendFileSync({json.dumps(str(note))}, '{name}\\n')\n")
        self.scripts.add(path)

    def hold(self, name, version):
        """The file of a version is not sent before the returned event is set."""
        gate = self.gates[f'/{name}/-/{name}-{version}.tgz'] = threading.Event()
        return gate

    def close(self):
        for g in self.gates.values():
            g.set()
        self.server.shutdown()
        self.server.server_close()
