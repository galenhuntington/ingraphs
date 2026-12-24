"""Check proof orchestration failure handling without enumerating n=19."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / 'proofs' / '19.sh'
COMMON = SCRIPT.with_name('common.sh')


class ProofScriptTests(unittest.TestCase):
    def test_common_creates_output_accepts_padded_counts_and_checks_pipelines(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            # BSD-like padding should not turn a correct count into failure.
            wc = root / 'wc'
            wc.write_text("#!/bin/sh\nprintf '       2\\n'\n")
            wc.chmod(0o755)
            env = os.environ | {'PATH': f'{root}:{os.environ["PATH"]}'}
            prefix = '. "$1"\nprintf "one\\ntwo\\n" > "$dir/count.txt"\n'
            for body, good in [('check_count example count.txt 2', True),
                               ('check_count example count.txt 3', False),
                               ('false | cat > "$dir/truncated"\necho UNSAFE', False)]:
                result = subprocess.run(['bash', '-c', prefix + body, 'test', str(COMMON)],
                                        cwd=root, env=env, capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode == 0, good, result.stderr)
                self.assertNotIn('UNSAFE', result.stdout)
            self.assertTrue((root / 'output').is_dir())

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
