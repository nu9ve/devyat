#!/usr/bin/env python3
"""Writes the notices of the third-party code Stalker ships: every crate linked into the suite's agent (and into the
engine, on Windows), with its license text, for one platform.

    python3 -I scripts/third-party.py <out.txt> [--target aarch64-apple-darwin] [--workspace <Cargo.toml>]…

Reads `cargo metadata --offline --locked`, so the crates must already be downloaded. It fails if a crate has neither a
license file nor one of the well-known texts below, because an app without the notice cannot be distributed. Standard
library only.
"""
import argparse
import collections
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NAMES = ('license', 'licence', 'copying', 'notice', 'unlicense', 'copyright')
MPL = 'Mozilla Public License 2.0: https://www.mozilla.org/MPL/2.0/. Este código se incluye sin cambios; su fuente está en la dirección de arriba.'


def shipped(manifest, target):
    """Crates that end inside the binaries: from the workspace's own, by normal dependencies only."""
    command = ['cargo', 'metadata', '--format-version', '1', '--offline', '--locked', '--filter-platform', target,
               '--manifest-path', str(manifest)]
    # From the manifest's folder, so its rust-toolchain.toml decides the compiler.
    data = json.loads(subprocess.run(command, check=True, capture_output=True, cwd=manifest.parent).stdout)
    packages = {p['id']: p for p in data['packages']}
    nodes = {n['id']: n for n in data['resolve']['nodes']}
    pending, seen = list(data['workspace_members']), set()
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        pending += [d['pkg'] for d in nodes[current]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
    # A crate without a registry is the suite's own.
    return [packages[i] for i in seen if packages[i]['source']]


def texts(package):
    folder = Path(package['manifest_path']).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(NAMES))
    return [f.read_text(encoding='utf-8', errors='replace').strip() for f in files]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('out', type=Path)
    parser.add_argument('--target', default='aarch64-apple-darwin')
    parser.add_argument('--workspace', type=Path, action='append')
    options = parser.parse_args()
    found = {}
    for manifest in options.workspace or [ROOT / 'agent/Cargo.toml']:
        for package in shipped(manifest.resolve(), options.target):
            found[package['name'], package['version']] = package
    groups, missing = collections.OrderedDict(), []
    for key in sorted(found):
        package = found[key]
        license = package['license'] or ''
        body = texts(package)
        if not body and 'MPL-2.0' in license:
            body = [MPL]
        if not body:
            # The crate names its license and authors but ships no text: say exactly that.
            if not license:
                missing.append(key[0])
                continue
            body = ['Licencia %s (https://spdx.org/licenses/). Autores: %s.' % (license, ', '.join(package['authors']) or package['name'])]
        groups.setdefault('\n\n'.join(body), []).append(package)
    if missing:
        sys.exit('Sin licencia declarada: ' + ', '.join(missing))
    lines = ['Código de terceros en Stalker', '',
             'Stalker incluye estas bibliotecas, con la licencia de cada una. El resto es de nu9ve.', '']
    for body, packages in groups.items():
        lines += ['=' * 80] + ['%s %s · %s · %s' % (p['name'], p['version'], p['license'] or 'ver abajo', p['repository'] or
                                                   'https://crates.io/crates/' + p['name']) for p in packages] + ['', body, '']
    options.out.parent.mkdir(parents=True, exist_ok=True)
    options.out.write_text('\n'.join(lines), encoding='utf-8')
    print('%d bibliotecas de terceros → %s' % (len(found), options.out))


if __name__ == '__main__':
    main()
