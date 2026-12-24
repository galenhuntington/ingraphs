"""CLI regressions for stdin, ownership, and multi-step successors."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from refine_repair import BINARY


@unittest.skipUnless(Path(BINARY).exists(), 'build graphy for CLI tests')
class SuccessorCliTests(unittest.TestCase):
    def run_successors(self, data, steps=1, method='owned', threads=1, internal=True):
        command = [BINARY, 'successors', '5', '-', '--steps', str(steps), '--method', method]
        if internal:
            command.append('-i')
        result = subprocess.run(command, input=data, text=True, capture_output=True, timeout=30,
                                env=os.environ | {'RAYON_NUM_THREADS': str(threads)})
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        self.assertEqual(len(lines), len(set(lines)), 'duplicate output')
        return result.stdout

    def test_steps_match_pipelines_and_methods(self):
        # One isomorphism class, deliberately repeated and relabelled.
        source = '1\n2\n512\n1\n'
        expected = source
        for steps in range(1, 5):
            expected = self.run_successors(expected, method='materialized')
            for method in ('owned', 'materialized'):
                serial = self.run_successors(source, steps, method, 1)
                parallel = self.run_successors(source, steps, method, 4)
                self.assertEqual(serial, parallel)
                self.assertEqual(sorted(serial.splitlines()), sorted(expected.splitlines()))
        self.assertEqual(self.run_successors('0\n', 12), '')
        self.assertEqual(self.run_successors('', 1000000), '')

    def test_public_labels_agree(self):
        owned = self.run_successors('1\n', 3, internal=False)
        materialized = self.run_successors('1\n', 3, 'materialized', internal=False)
        self.assertEqual(sorted(owned.splitlines()), sorted(materialized.splitlines()))

    def test_zero_steps_rejected_before_reading_input(self):
        result = subprocess.run([BINARY, 'successors', '5', '/nonexistent', '--steps', '0'],
                                capture_output=True, text=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('--steps', result.stderr)
        self.assertNotIn('Error reading', result.stderr)

    def test_dash_file_csv_and_graph6_readers_agree(self):
        for data in ('0\n1\n3\n', '0,None\n1,Some(3)\n3,None\n', 'D??\nD_?\nDo?\n'):
            with tempfile.TemporaryDirectory() as directory:
                source = Path(directory) / 'graphs'
                source.write_text(data)
                command = [BINARY, 'cull', '5', str(source), '-l', '0', '--batch-size', '2']
                from_file = subprocess.run(command, capture_output=True, text=True, check=True, timeout=10)
                command[3] = '-'
                from_stdin = subprocess.run(command, input=data, capture_output=True, text=True,
                                            check=True, timeout=10)
                self.assertEqual(from_file.stdout, from_stdin.stdout)
                self.assertIn('Candidates: 3', from_stdin.stderr)


if __name__ == '__main__':
    unittest.main()
