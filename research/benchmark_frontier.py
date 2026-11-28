#!/usr/bin/env python3
"""Bounded old/new CLI comparison, including exact output and peak process RSS.

The sampled successor input is only a performance workload, NOT a complete
frontier or evidence for a bound. Uses GNU /usr/bin/time. Does not alter inputs.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('operation', choices=['successors', 'cull'])
    parser.add_argument('order', type=int)
    parser.add_argument('candidates')
    parser.add_argument('--binary', required=True)
    parser.add_argument('--baseline', required=True)
    library = parser.add_mutually_exclusive_group()
    library.add_argument('--library-file')
    library.add_argument('--library-proof', help='benchmark with the union of decimal --seeds/-l lists in a proof script')
    parser.add_argument('--limit', type=int, default=10000)
    parser.add_argument('--threads', type=int, nargs='+', default=[1, 6])
    parser.add_argument('--repeat', type=int, default=1)
    parser.add_argument('--timeout', type=float, default=180)
    args = parser.parse_args()
    if min(args.limit, args.repeat, *args.threads) < 1 or not 0 < args.timeout < float('inf'):
        parser.error('limits, threads, repeats and timeout must be positive and finite')
    if args.operation == 'cull' and not (args.library_file or args.library_proof):
        parser.error('cull needs --library-file or --library-proof')
    with tempfile.TemporaryDirectory(prefix='graphy-frontier-benchmark-') as directory:
        sample = Path(directory) / 'sample.txt'
        if args.library_proof:
            lists = re.findall(r'(?:--seeds|--library|-l)\s+([0-9,]+)', Path(args.library_proof).read_text())
            hosts = list(dict.fromkeys(h for values in lists for h in values.split(',')))
            if not hosts:
                parser.error('no decimal seed/library lists found in the proof script')
            library_path = Path(directory) / 'library.txt'
            library_path.write_text(''.join(f'{h}\n' for h in hosts))
            args.library_file = str(library_path)
        input_rows = 0
        with open(args.candidates, 'rb') as source, sample.open('wb') as target:
            for _ in range(args.limit):
                line = source.readline()
                if not line:
                    break
                target.write(line)
                input_rows += 1
        expected = None
        for index, binary in enumerate((args.baseline, args.binary)):
            for threads in (args.threads[:1] if index == 0 else args.threads):
                for repeat in range(args.repeat):
                    command = [str(Path(binary).resolve()), args.operation, str(args.order), str(sample)]
                    command += ['--internal-labels'] if args.operation == 'successors' else ['-f', args.library_file]
                    with tempfile.TemporaryFile() as output:
                        started = time.monotonic()
                        process = subprocess.Popen(['/usr/bin/time', '-f', 'BENCH_RSS_KIB:%M', *command],
                            stdout=output, stderr=subprocess.PIPE, start_new_session=True,
                            env=os.environ | {'RAYON_NUM_THREADS': str(threads)})
                        try:
                            _, error = process.communicate(timeout=args.timeout)
                        except BaseException:
                            try:
                                os.killpg(process.pid, signal.SIGKILL)
                            except ProcessLookupError:
                                pass
                            process.communicate()
                            raise
                        seconds = time.monotonic() - started
                        if process.returncode:
                            raise RuntimeError(error.decode(errors='replace'))
                        output.seek(0)
                        digest = hashlib.file_digest(output, 'sha256').hexdigest()
                        output.seek(0)
                        rows = sum(1 for _ in output)
                    if expected is None:
                        expected = digest
                    if digest != expected:
                        raise RuntimeError(f'OUTPUT MISMATCH for {binary}, threads={threads}')
                    rss = int(error.decode().rsplit('BENCH_RSS_KIB:', 1)[1].strip())
                    print(json.dumps(dict(operation=args.operation, n=args.order, input=args.candidates,
                                          input_rows=input_rows, binary=binary, threads=threads, repeat=repeat, seconds=seconds,
                                          rss_kib=rss, output_rows=rows, sha256=digest)), flush=True)


if __name__ == '__main__':
    main()
