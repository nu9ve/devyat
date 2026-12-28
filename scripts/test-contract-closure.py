#!/usr/bin/env python3
"""Disposable volumes, nüün's real engine and the real Clipper CLI, with this repo's Devyat binary as producer.

Since nüün F5 (g) (2026-11-29) there is no Python `media/` nor `tests/test_media_closure.py`: nüün ported those
flows to tests/test_engine_closure.py (`EngineClosureTests`, its `EngineFixture` on fake disks), which already runs
Devyat's `devyat-session`. Here they run with the binary of this checkout (`DEVYAT_TEST_BINARY`, else
apps/mac/.build/debug/devyat-session): publication of a revision, Clipper's adoption keeping the old queue and history, and
an offline failure keeping the old revision. What reached into Python's internals (the crash hook inside
`publish_revision`) left with it; the producer's crash recovery is covered by scripts/test-retitle-bridge.py.
No personal catalog or media; no runtime cross-repo imports are added to Devyat.
"""
import os
from pathlib import Path
import sys
import unittest

REPO = Path(__file__).resolve().parents[1]
# nüün's checkout: DEVYAT_TEST_NUUN, or next to this repo.
NUUN = Path(os.environ.get('DEVYAT_TEST_NUUN', str(REPO.parent / 'n-creator-utils')))
if not (NUUN / 'tests').is_dir():
    sys.exit(f'needs a nüün checkout: set DEVYAT_TEST_NUUN (looked in {NUUN})')
sys.path[:0] = [str(NUUN / 'tests')]
import test_engine_closure as closure  # noqa: E402

closure.BINARY = Path(os.environ.get('DEVYAT_TEST_BINARY', str(REPO / 'apps/mac/.build/debug/devyat-session')))

TESTS = [
    'test_real_publication_adoption_preserves_old_queue_and_history',
    'test_publication_offline_failure_keeps_old',
]

if __name__ == '__main__':
    suite = unittest.TestSuite(closure.EngineClosureTests(name) for name in TESTS)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    # A missing engine, Clipper or ffmpeg is not a successful integration run.
    sys.exit(0 if result.wasSuccessful() and not result.skipped else 1)
