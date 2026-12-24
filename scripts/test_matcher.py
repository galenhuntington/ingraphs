"""End-to-end checks for prepared matching, library reuse and the n=18 regression."""

import csv
from functools import lru_cache
import io
from itertools import permutations
import os
from pathlib import Path
import re
import select
import subprocess
import tempfile
import unittest

from graphy_binary import require
from refine_repair import BINARY


@lru_cache(maxsize=None)
def labelled_copies(n, graph):
    edges = [(a, b) for b in range(n) for a in range(b)
             if graph >> (b * (b - 1) // 2 + a) & 1]
    result = set()
    for permutation in permutations(range(n)):
        copy = 0
        for a, b in edges:
            u, v = sorted((permutation[a], permutation[b]))
            copy |= 1 << (v * (v - 1) // 2 + u)
        result.add(copy)
    return result


def refutes(n, candidate, host):
    full = (1 << (n * (n - 1) // 2)) - 1
    return not any(copy & colour == copy
                   for copy in labelled_copies(n, candidate)
                   for colour in (host, full ^ host))


@unittest.skipUnless(Path(BINARY).exists(), "build graphy for matcher CLI tests")
class MatcherCliTests(unittest.TestCase):
    def command(self, *args, data=None, threads=1):
        return subprocess.run([BINARY, *map(str, args)], input=data, text=True,
                              capture_output=True, check=True, timeout=30,
                              env=dict(os.environ, RAYON_NUM_THREADS=str(threads)))

    def test_bulk_cull_and_seed_seek_against_independent_permutations(self):
        n = 4
        candidates = list(range(64)) + list(reversed(range(64)))
        hosts = [0, 1, 7, 11, 12, 30, 45, 63]
        expected = [(candidate, next((h for h in hosts if refutes(n, candidate, h)), None))
                    for candidate in candidates]
        data = ''.join(f'{candidate}\n' for candidate in candidates)
        with tempfile.TemporaryDirectory() as directory:
            library = Path(directory) / 'hosts.txt'
            library.write_text(''.join(f'{h}\n' for h in hosts))
            for threads in (1, 4):
                result = self.command('cull', n, '/dev/stdin', '-f', library,
                                      '--batch-size', 7, data=data, threads=threads)
                actual = [(int(candidate), None if hit == 'None' else int(hit[5:-1]))
                          for candidate, hit in csv.reader(io.StringIO(result.stdout))]
                self.assertEqual(actual, expected)
                result = self.command('cull', n, '/dev/stdin', '-f', library,
                                      '--survivors', '--batch-size', 7, data=data, threads=threads)
                self.assertEqual(list(map(int, result.stdout.splitlines())),
                                 [g for g, hit in expected if hit is None])
                self.assertIn(f'Candidates: {len(candidates)}, survivors:', result.stderr)
            # The adaptive timing order may choose a different first witness;
            # survivor decisions must agree, and every returned witness is checked.
            result = self.command('ingraph-seek', n, '/dev/stdin', '--seed-file', library,
                                  '--bailout', 0, '--expiration', 0, data=data)
            lines = result.stdout.splitlines()
            self.assertEqual(len(lines), len(expected))
            for line, (candidate, hit) in zip(lines, expected):
                self.assertEqual(int(line.split(',')[0]), candidate)
                match = re.search(r'\((?:Some\((\d+)\)|None), \d+\)', line)
                self.assertIsNotNone(match)
                actual = int(match[1]) if match[1] else None
                self.assertEqual(actual is None, hit is None)
                if actual is not None:
                    self.assertIn(actual, hosts)
                    self.assertTrue(refutes(n, candidate, actual))

    def test_expiration_still_removes_prepared_library_entries(self):
        for expiration in (0, 1):
            result = self.command('ingraph-seek', 4, '/dev/stdin', '--seeds', 45,
                                  '--bailout', 0, '--expiration', expiration, data='0\n0\n7\n')
            last = result.stdout.splitlines()[-1]
            if expiration == 0:
                self.assertIn('(Some(45), 0)', last)
            else:
                self.assertIn('(None, 1)', last)

    def test_cull_flushes_a_batch_before_input_eof(self):
        process = subprocess.Popen(
            [BINARY, 'cull', '4', '/dev/stdin', '-l', '45', '--survivors', '--batch-size', '2'],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            env=dict(os.environ, RAYON_NUM_THREADS='2'))
        try:
            process.stdin.write('7\n0\n')
            process.stdin.flush()
            self.assertTrue(select.select([process.stdout], [], [], 10)[0],
                            'cull waited for EOF instead of emitting the completed batch')
            self.assertEqual(process.stdout.readline(), '0\n')
            output, error = process.communicate('63\n', timeout=10)
            self.assertEqual(process.returncode, 0, error)
            self.assertEqual(output, '')
            self.assertIn('Candidates: 3, survivors: 1', error)
        finally:
            if process.poll() is None:
                process.kill()
                process.communicate()
            for stream in (process.stdin, process.stdout, process.stderr):
                stream.close()

    def test_cull_empty_inputs_and_invalid_library_options(self):
        with tempfile.TemporaryDirectory() as directory:
            library = Path(directory) / 'empty.txt'
            library.touch()
            for args, data, output in (([], '', ''), ([], '7\n0\n', '7,None\n0,None\n'),
                                       (['-s'], '7\n0\n', '7\n0\n')):
                result = self.command('cull', 4, '/dev/stdin', '-f', library, *args, data=data)
                self.assertEqual(result.stdout, output)
            for options in ([], ['-f', str(library), '-l', '45'], ['-l', '45', '--batch-size', '0']):
                result = subprocess.run([BINARY, 'cull', '4', '/dev/stdin', *options],
                                        input='', text=True, capture_output=True, timeout=10)
                self.assertNotEqual(result.returncode, 0)

    def test_refstat_uses_new_cli_and_does_not_hide_failures(self):
        script = Path(__file__).with_name('refstat.sh')
        with tempfile.TemporaryDirectory() as directory:
            candidates = Path(directory) / 'candidates.txt'
            candidates.write_text('0\n7\n63\n')
            command = ['bash', str(script), str(candidates), '10', '4']
            result = subprocess.run(command, input='45', capture_output=True, text=True,
                                    env=dict(os.environ, GRAPHY_BINARY=BINARY), timeout=15)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertRegex(result.stdout, r'^45 \S+ 2 complete\n')
            # The final timestamp closes the last timing interval.
            lines = result.stdout.splitlines()
            self.assertEqual(len(lines), 2)
            self.assertRegex(lines[-1], r'^\d{4}-\d\d-\d\dT')
            result = subprocess.run(command, input='45\n', capture_output=True, text=True,
                                    env=dict(os.environ, GRAPHY_BINARY='/nonexistent'), timeout=15)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('error', result.stdout)

    def test_mixed_inferred_orders(self):
        self.assertEqual(self.command('is-subgraph', 7, '/', 1).stdout.strip(), 'false')
        self.assertEqual(self.command('is-subgraph', 1, '/', 7).stdout.strip(), 'true')

    def test_eighteen_vertex_regression(self):
        if require(BINARY)['max_order'] < 18:
            self.skipTest('requires u256')
        candidate = 1329268563080305633988669656996007944
        host = 615220134502691169874691659634381667188743
        complement = ((1 << 153) - 1) ^ host
        self.assertEqual(self.command('is-subgraph', candidate, '/', host).stdout.strip(), 'false')
        self.assertEqual(self.command('is-subgraph', candidate, '/', complement).stdout.strip(), 'true')
        # A root packing rejection in one colour is NOT a two-colour refutation.
        with tempfile.TemporaryDirectory() as directory:
            library = Path(directory) / 'host.txt'
            library.write_text(f'{host}\n')
            result = self.command('cull', 18, '/dev/stdin', '-f', library, data=f'{candidate}\n')
            self.assertEqual(result.stdout.strip(), f'{candidate},None')

    def test_nineteen_vertex_search_order_regression(self):
        if require(BINARY)['max_order'] < 19:
            self.skipTest('requires u256')
        candidate = 87113615200323327254489270912151144955906
        host = 2911663259890836932966738945065789369707449548800
        for colour in (host, ((1 << 171) - 1) ^ host):
            self.assertEqual(self.command('is-subgraph', candidate, '/', colour).stdout.strip(), 'true')


if __name__ == '__main__':
    unittest.main()
