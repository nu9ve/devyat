#!/usr/bin/env python3
"""Run after generating origin/events via DEVYAT_KEEP_DIR Swift fixtures.
No integrations discoverable via PATH; all recovery writes are outside bundles.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
FIXTURES = Path(os.environ.get('DEVYAT_KEEP_DIR', '/private/tmp/devyat-closure-fixtures'))
BINARY = Path(os.environ.get('DEVYAT_TEST_BINARY', str(REPO / 'apps/mac/.build/debug/devyat-session')))


def hashes(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in root.rglob('*') if p.is_file()}


class Standalone(unittest.TestCase):
    def test_completed_and_interrupted_recovery_without_integrations(self):
        with tempfile.TemporaryDirectory(prefix='devyat-standalone-') as temporary:
            root = Path(temporary)
            env = dict(os.environ, PATH='/nonexistent-devyat-fixture', HOME=str(root),
                       DEVYAT_ARCHIVER=str(root / 'absent-nuun.py'))
            def run(*args):
                result = subprocess.run([str(BINARY), *map(str, args)], env=env,
                                        capture_output=True, text=True, timeout=30)
                self.assertEqual(result.returncode, 0, result.stderr)
                return result
            for status in ('completed', 'interrupted'):
                with self.subTest(status=status):
                    bundle = root / (status + '.devyat')
                    shutil.copytree(FIXTURES / 'origin.devyat', bundle)
                    manifest = bundle / 'manifest.json'
                    value = json.loads(manifest.read_bytes())
                    self.assertEqual(value['status'], 'completed')
                    value['status'] = status
                    manifest.write_text(json.dumps(value))
                    before = hashes(bundle)
                    run('info', bundle)
                    run('inspect', bundle)
                    voice = root / (status + '.wav')
                    backup = root / (status + '.mov')
                    run('voice', bundle, voice)
                    run('backup', bundle, backup)
                    self.assertGreater(voice.stat().st_size, 100)
                    self.assertGreater(backup.stat().st_size, 100)
                    self.assertEqual(hashes(bundle), before)
            events = FIXTURES / 'events.devyat'
            before = hashes(events)
            output = root / 'highlights.json'
            run('highlights', events, output)
            self.assertTrue(json.loads(output.read_bytes()))
            self.assertEqual(hashes(events), before)


if __name__ == '__main__':
    unittest.main(verbosity=2)
