#!/usr/bin/env python3
"""nüün's real engine (as coordinator) + Devyat's real binary (as producer); synthetic Clipper dependency CLI,
isolated state. Run after `swift build --package-path apps/mac`. Never reads personal media, catalog or Clipper state.

Since nüün F5 (g) (2026-11-29) there is no Python `media/`: the coordinator is `nuun-engine` built with its
`fixture` feature, through `EngineFixture` of n-creator-utils/tests/nuun_fixture.py, on fake disks. What the
Python catalog did by hand (blocking rows, metadata) is written to its SQLite between calls; the engine opens it on
every request. `NUUN_FIXTURE_ENGINE` names a built engine; otherwise the fixture builds it once with cargo.
"""
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time
import unittest
import uuid
from unittest import mock

REPO = Path(__file__).resolve().parents[1]
# nüün's checkout: DEVYAT_TEST_NUUN, or next to this repo.
NUUN = Path(os.environ.get('DEVYAT_TEST_NUUN', str(REPO.parent / 'n-creator-utils')))
if not (NUUN / 'tests').is_dir():
    sys.exit(f'needs a nüün checkout: set DEVYAT_TEST_NUUN (looked in {NUUN})')
sys.path.insert(0, str(NUUN / 'tests'))
from nuun_fixture import EngineFixture, EngineError, available  # noqa: E402

BINARY = Path(os.environ.get('DEVYAT_TEST_BINARY', str(REPO / 'apps/mac/.build/debug/devyat-session')))


@unittest.skipUnless(available(), 'needs the fixture engine of nüün (NUUN_FIXTURE_ENGINE or cargo)')
class Bridge(unittest.TestCase):
    # A session of before 2026-12-28; `Devyat` below runs the same cases on a new one.
    maker = 'stalker'

    def setUp(self):
        self.fixture = EngineFixture(register=False)
        self.root = self.fixture.root
        self.home = self.fixture.home
        self.source = self.fixture.source / f'original.{self.maker}'
        self.source.mkdir()
        self.manifest = json.loads((REPO / 'fixtures/retitle/stalker-v3.json').read_bytes())
        self.manifest['producer'] = self.maker
        self.manifest['sessionID'] = str(uuid.uuid4()).upper()
        self.manifest['project'] = {'version': 1, 'name': 'old', 'country': 'mx'}
        (self.source / 'manifest.json').write_text(json.dumps(self.manifest))
        (self.source / 'sources').mkdir()
        for name in ['screen.mov', 'mic.wav', 'sources/mic.mov', 'sources/system.mov', 'events.ndjson', 'highlights.json']:
            (self.source / name).write_bytes(bytes(range(256)) * 32)
        self.before = self.snapshot(self.source)
        self.report = self.root / 'deps.json'
        self.report.write_text(json.dumps({'schema': 'clipper-library-deps/1', 'capabilities': ['media-release-lock/1'], 'projects': [], 'offline_projects': []}))
        self.clipper = self.root / 'clipper-fixture'
        self.clipper.write_text('#!/usr/bin/env python3\nimport os\nfrom pathlib import Path\nprint(Path(os.environ["RETITLE_DEPS"]).read_text())\n')
        self.clipper.chmod(0o700)
        self.settings(stalker_executable=str(BINARY), clipper_executable=str(self.clipper))
        self.env = {'STALKER_RETITLE_FIXTURE_ROOT': str(self.root), 'RETITLE_DEPS': str(self.report),
                    'CLIPPER_PROJECTS_ROOT': str(self.root / 'projects')}
        self.stack = contextlib.ExitStack()
        self.stack.enter_context(mock.patch.dict(os.environ, self.env))
        self.req = dict(operation_id=str(uuid.uuid4()), path=str(self.source), session_id=self.manifest['sessionID'],
                        expected_manifest_sha256=hashlib.sha256((self.source / 'manifest.json').read_bytes()).hexdigest(),
                        project={'version': 1, 'name': 'nuevo', 'country': 'mx'})

    def tearDown(self):
        self.stack.close()
        self.fixture.close()

    # nüün: the engine for the coordinator, SQLite for what no method writes.
    def settings(self, **values):
        return self.fixture.call('integration_settings', values)

    def retitle(self):
        return self.fixture.call('retitle_capture', self.req)

    def sql(self, statement, values=()):
        with contextlib.closing(sqlite3.connect(self.home / 'catalog.sqlite3')) as db:
            db.execute(statement, values)
            db.commit()

    def metadata(self, key):
        with contextlib.closing(sqlite3.connect(f'file:{self.home / "catalog.sqlite3"}?mode=ro', uri=True)) as db:
            row = db.execute('SELECT value FROM metadata WHERE key=?', (key,)).fetchone()
        return json.loads(row[0]) if row else None

    def set_metadata(self, key, value):
        self.sql('INSERT OR REPLACE INTO metadata(key, value) VALUES(?, ?)', (key, json.dumps(value)))

    # devyat: its own producer, `devyat-session nuun-retitle <action> --json`.
    def producer(self, action, request=None):
        result = subprocess.run([str(BINARY), 'nuun-retitle', action, '--json'], input=json.dumps(request or {}).encode(),
                                capture_output=True, env=dict(os.environ, HOME=str(self.root)))
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        return json.loads(result.stdout)

    def snapshot(self, root):
        return {str(p.relative_to(root)): p.read_bytes() for p in root.rglob('*') if p.is_file()}

    def assert_intact(self, target):
        after = self.snapshot(target)
        self.assertEqual({k: v for k, v in self.before.items() if k != 'manifest.json'}, {k: v for k, v in after.items() if k != 'manifest.json'})
        old, new = json.loads(self.before['manifest.json']), json.loads(after['manifest.json'])
        old['project'] = self.req['project']
        self.assertEqual(new, old)

    def expect_block(self, code):
        with self.assertRaises(EngineError) as error:
            self.retitle()
        self.assertEqual(error.exception.code, code, error.exception.message)
        self.assertEqual(self.snapshot(self.source), self.before)

    def engine_wrapper(self):
        """The engine as devyat finds it (`DEVYAT_ARCHIVER`), on this catalog and this HOME."""
        wrapper = self.root / 'nuun-fixture'
        wrapper.write_text('#!/bin/sh\nHOME=%s exec %s --state-dir %s "$@"\n' % (self.root, self.fixture.engine, self.home))
        wrapper.chmod(0o700)
        return wrapper

    def test_allowed_idempotent_schema_and_collision(self):
        taken = self.source.parent / f'26OCT28-100000_{self.maker.upper()}_03-48_MX-NUEVO[].{self.maker}'
        taken.mkdir()
        result = self.retitle()
        self.assertEqual(result['state'], 'applied')
        self.assertTrue(result['result']['path'].endswith(f'_{self.maker.upper()}_03-48_MX-NUEVO-2[].{self.maker}'))
        self.assertEqual(self.retitle(), result)
        self.assert_intact(Path(result['result']['path']))
        self.assertEqual(list(taken.iterdir()), [])
        try:
            import jsonschema
        except ImportError:
            self.skipTest('jsonschema is not installed')
        validator = jsonschema.Draft202012Validator(json.loads((REPO / 'fixtures/retitle/stalker-retitle.schema.json').read_text()), format_checker=jsonschema.FormatChecker())
        validator.validate(result['request'])
        validator.validate(result['result'])
        validator.validate(self.producer('capabilities'))

    def test_archived_history_blocks(self):
        self.sql('INSERT INTO sessions VALUES(?,?,?)', (self.req['session_id'].lower(), 'historical', 'fixture'))
        self.expect_block('retitle_archived')

    def test_active_reviewed_and_release_plans_block(self):
        for key, value in [('reviewed-plan:fixture', {'id': 'fixture', 'sessions': [self.req['session_id'].lower()]}), ('release:fixture', {'state': 'pending'})]:
            self.set_metadata(key, value)
            self.expect_block('retitle_plan_active')
            self.sql('DELETE FROM metadata WHERE key=?', (key,))

    def test_ingest_job_references_block(self):
        plan = json.dumps({'units': [{'session_id': self.req['session_id'].lower()}]})
        self.sql('INSERT INTO jobs VALUES(?,?,?,?,?,?,?)', ('fixture', 'digest', plan, 'completed', None, 'now', 'now'))
        self.expect_block('retitle_plan_active')

    def test_clipper_in_use_and_idle_reference_block(self):
        data = json.loads(self.report.read_text())
        for in_use in (True, False):
            data['projects'] = [{'clipper_root': str(self.root / 'edit'), 'relinks': [], 'assets': [{'asset_id': 'fixture', 'path': str(self.source), 'items': [], 'queued_exports': [], 'in_use': in_use}]}]
            self.report.write_text(json.dumps(data))
            self.expect_block('retitle_dependencies')

    def test_retryable_queue_snapshot_blocks(self):
        queue = self.root / 'projects/.export-queue/queue.json'
        queue.parent.mkdir(parents=True)
        for status in ('failed', 'cancelled', 'pending'):
            queue.write_text(json.dumps({'schema_version': 1, 'jobs': [{'id': 'fixture', 'status': status, 'sources': {str(self.source / 'mic.wav'): {}}}]}))
            self.expect_block('retitle_dependencies')

    def test_unknown_offline_and_old_capability_block(self):
        data = json.loads(self.report.read_text())
        data['offline_projects'] = ['unmounted']
        self.report.write_text(json.dumps(data)); self.expect_block('retitle_dependencies')
        data['offline_projects'] = []; data['capabilities'] = []
        self.report.write_text(json.dumps(data)); self.expect_block('clipper_upgrade_required')
        self.report.write_text('{}'); self.expect_block('clipper_invalid')

    def test_absent_producer_and_direct_writer_block(self):
        self.settings(stalker_executable=str(self.root / 'missing'))
        self.expect_block('stalker_upgrade_required')
        request = dict(self.req, schema='stalker-coordinated-retitle/1', session_id=self.req['session_id'].lower(), catalog_id=str(self.home))
        child = subprocess.run([str(BINARY), 'nuun-retitle', 'apply', '--json'], input=json.dumps(request).encode(), capture_output=True)
        self.assertNotEqual(child.returncode, 0)
        self.assertIn(b'authorization_required', child.stderr)
        self.assertEqual(self.snapshot(self.source), self.before)

    def crash_recovery(self, stage):
        with mock.patch.dict(os.environ, {'STALKER_RETITLE_FIXTURE_CRASH': stage}):
            with self.assertRaises(EngineError):
                self.retitle()
        operation = self.metadata('retitle:' + self.req['operation_id'])
        self.assertEqual(operation['state'], 'pending')
        status = self.producer('status', operation['request'])
        self.assertEqual(status['status'], 'applied' if stage == 'applied' else ('not_found' if stage == 'before_intent' else 'pending'))
        # Recovery is dispatched by the current coordinator under both locks: no direct producer apply, no journal edits.
        result = self.retitle()
        self.assertEqual(result['state'], 'applied')
        self.assert_intact(Path(result['result']['path']))
        self.assertEqual(self.retitle(), result)

    def test_incompatible_producer_capability_blocks(self):
        old = self.root / 'old-devyat'
        old.write_text("#!/usr/bin/env python3\nprint(" + repr(json.dumps({"schema": "stalker-capabilities/1", "capabilities": []})) + ")\n")
        old.chmod(0o700)
        self.settings(stalker_executable=str(old))
        self.expect_block('stalker_upgrade_required')

    def test_unknown_coordinator_response_is_not_success(self):
        # A `.py` archiver is the legacy CLI: its answer is read as is, and «partial» is not a success.
        wrapper = self.root / 'unknown.py'
        wrapper.write_text("print(" + repr(json.dumps({"ok": True, "data": {"state": "partial"}})) + ")\n")
        env = dict(os.environ, DEVYAT_ARCHIVER=str(wrapper), NU9VE_MEDIA_HOME=str(self.home))
        result = subprocess.run([str(BINARY), 'retitle', str(self.source), 'nuevo', 'mx', '--confirm-no-external-consumers'], env=env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'coordinator_unknown', result.stderr)
        self.assertEqual(self.snapshot(self.source), self.before)
        self.assertTrue((self.root / 'client/client-intent.json').exists())

    def test_common_cli_client_coordinator_down_then_retry(self):
        # devyat's own CLI client goes to the engine through `serve`, as the app does (no `rpc`, build 15).
        # The intent keeps the engine's path: the retry comes back to the same one, now there.
        missing = self.root / 'nuun-fixture'
        env = dict(os.environ, DEVYAT_ARCHIVER=str(missing))
        command = [str(BINARY), 'retitle', str(self.source), 'nuevo', 'mx', '--confirm-no-external-consumers']
        down = subprocess.run(command, capture_output=True, env=env)
        self.assertNotEqual(down.returncode, 0)
        self.assertIn(b'Retitle sin confirmar', down.stderr)
        self.assertEqual(self.snapshot(self.source), self.before)
        intent = (self.root / 'client/client-intent.json').read_bytes()
        self.assertEqual(self.engine_wrapper(), missing)
        result = subprocess.run(command, capture_output=True, env=env)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        self.assertIn(b'Retitle confirmado', result.stdout)
        self.assertFalse((self.root / 'client/client-intent.json').exists())
        prior = json.loads(intent)
        op = self.metadata('retitle:' + prior['operation'])
        self.assertEqual(op['state'], 'applied')
        self.assert_intact(Path(op['result']['path']))

    def test_coordinator_death_keeps_both_inherited_locks(self):
        request = json.dumps({'id': 1, 'method': 'retitle_capture', 'params': self.req})
        env = dict(self.fixture.environment(), STALKER_RETITLE_FIXTURE_PAUSE='rename')
        child = subprocess.Popen(self.fixture.command('rpc'), env=env, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        child.stdin.write(request.encode()); child.stdin.close()
        try:
            deadline = time.monotonic() + 12
            while not (self.root / 'entered').exists():
                self.assertLess(time.monotonic(), deadline)
                time.sleep(.02)
            child.kill(); child.wait(timeout=5)
            for path in [self.root / '.cache/clipper/.media-access.lock', self.home / 'writer.lock']:
                with path.open('a+') as handle:
                    with self.assertRaises(BlockingIOError): fcntl.flock(handle, fcntl.LOCK_SH | fcntl.LOCK_NB)
        finally:
            (self.root / 'resume').touch()
            if child.poll() is None: child.kill(); child.wait(timeout=5)
            child.stderr.close()
        operation = self.metadata('retitle:' + self.req['operation_id'])
        deadline = time.monotonic() + 12
        while self.producer('status', operation['request'])['status'] != 'applied':
            self.assertLess(time.monotonic(), deadline); time.sleep(.02)
        # Wait for the orphan producer to exit and close its inherited descriptors.
        while True:
            with (self.home / 'writer.lock').open('a+') as handle:
                try:
                    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    fcntl.flock(handle, fcntl.LOCK_UN)
                    break
                except BlockingIOError:
                    self.assertLess(time.monotonic(), deadline); time.sleep(.02)
        result = self.retitle()
        self.assert_intact(Path(result['result']['path']))


for stage in ('before_intent', 'intent', 'before_rename', 'rename', 'before_manifest', 'manifest', 'before_registry', 'registry', 'before_applied', 'applied'):
    def test(self, stage=stage):
        self.crash_recovery(stage)
    setattr(Bridge, 'test_crash_' + stage, test)

@unittest.skipUnless(available(), 'needs the fixture engine of nüün (NUUN_FIXTURE_ENGINE or cargo)')
class Devyat(Bridge):
    maker = 'devyat'


if __name__ == '__main__':
    unittest.main(verbosity=2)
