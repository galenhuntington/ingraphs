"""Check proof orchestration failure handling without enumerating n=19."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / 'proofs' / '19.sh'


class ProofScriptTests(unittest.TestCase):
    def test_failures_never_publish_a_completed_stage_or_a_bound(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            geng = root / 'geng'
            geng.write_text('#!/bin/sh\necho 0\n[ "$PROOF_TEST_FAILURE" != geng ]\n')
            geng.chmod(0o755)
            graphy = root / 'fake graphy'
            graphy.write_text('''#!/usr/bin/env python3
import os, sys
failure = os.environ['PROOF_TEST_FAILURE']
if sys.argv[-1] == '/dev/stdin':
    sys.stdin.read()
    print(0)
elif sys.argv[1] == 'successors':
    print(0)
    if failure == 'successors' and sys.argv[-1].endswith('/20.txt'):
        sys.exit(7)
elif failure == 'survivors':
    print(0)
''')
            graphy.chmod(0o755)
            for failure in ('geng', 'successors', 'survivors', 'none'):
                destination = root / f'proof {failure}'
                env = os.environ | dict(PATH=f'{root}:{os.environ["PATH"]}',
                                        GRAPHY_BINARY=str(graphy), PROOF_TEST_FAILURE=failure)
                result = subprocess.run(['bash', str(SCRIPT), str(destination)],
                                        env=env, capture_output=True, text=True, timeout=15)
                if failure == 'none':
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn('Verified: no universal ingraph', result.stdout)
                    self.assertFalse(list(destination.glob('*.partial')))
                else:
                    self.assertNotEqual(result.returncode, 0)
                    self.assertNotIn('Verified: no universal ingraph', result.stdout)
                if failure == 'geng':
                    self.assertFalse((destination / '19.txt').exists())
                if failure == 'successors':
                    self.assertTrue((destination / '20.txt').exists())
                    self.assertFalse((destination / '21.txt').exists())
                # Existing results must not be overwritten by another invocation.
                before = {p.name: p.read_bytes() for p in destination.iterdir()}
                again = subprocess.run(['bash', str(SCRIPT), str(destination)],
                                       env=env, capture_output=True, text=True, timeout=15)
                self.assertNotEqual(again.returncode, 0)
                self.assertEqual(before, {p.name: p.read_bytes() for p in destination.iterdir()})


if __name__ == '__main__':
    unittest.main()
