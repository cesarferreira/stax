#!/usr/bin/env python3
"""Time daily stax commands against disposable local repositories only."""

import argparse
import os
import re
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def benchmark(root, args):
    repo = root / 'repo'
    repo.mkdir()
    remote = root / 'origin.git'
    env = {key: os.environ[key] for key in ('PATH', 'SYSTEMROOT') if key in os.environ}
    env.update(HOME=str(root), GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM='1',
               GIT_ALLOW_PROTOCOL='file', GIT_TERMINAL_PROMPT='0', STAX_DISABLE_UPDATE_CHECK='1')

    def run(*cmd, data=''):
        result = subprocess.run(cmd, cwd=repo, env=env, input=data, text=True, capture_output=True)
        if result.returncode:
            raise SystemExit(f'{cmd}: {result.stderr}')
        return result

    def git(*cmd, **kwargs):
        return run('git', *cmd, **kwargs).stdout.strip()

    git('init', '-q', '-b', 'main')
    git('config', 'user.name', 'Benchmark')
    git('config', 'user.email', 'bench@example.invalid')
    git('config', 'gc.auto', '0')
    for i in range(args.files):
        folder = repo / f'package-{i // 500}'
        if i % 500 == 0:
            folder.mkdir()
        (folder / f'file-{i}').write_text('fixture\n')
    git('add', '.')
    git('commit', '-qm', 'Initialize fixture', '--allow-empty')
    for i in range(args.depth):
        git('commit', '--allow-empty', '-qm', f'History {i}')
    git('clone', '--bare', '-q', '.', remote)
    tip = git('rev-parse', 'HEAD')
    git('--git-dir', remote, 'update-ref', '--stdin', data=''.join(
        f'create refs/heads/team/topic-{i} {tip}\n' for i in range(args.refs)))
    git('--git-dir', remote, 'pack-refs', '--all')
    url = 'https://benchmark.invalid/team/project.git'
    git('remote', 'add', 'origin', url)
    git('config', f'url.{remote.as_uri()}.insteadOf', url)
    git('fetch', '-q', 'origin')
    git('pack-refs', '--all')
    run(args.bin, 'init', '--trunk', 'main')
    for i in range(args.worktrees):
        git('worktree', 'add', '-q', '--detach', root / f'wt-{i}')
    for i in range(args.stack):
        run(args.bin, 'c', f'base-{i}')
        git('commit', '-qm', f'Stack {i}', '--allow-empty')
    parent = git('branch', '--show-current')
    samples = {}

    def measure(label, *cmd):
        start = time.perf_counter()
        result = run(args.bin, '--trace', *cmd)
        ms = (time.perf_counter() - start) * 1000
        counts = re.findall(r'\[trace\] (\d+) git commands', result.stderr)
        samples.setdefault(label, []).append((ms, int(counts[-1]) if counts else None))

    for i in range(args.runs + 1):
        git('checkout', '-q', parent)
        measure('create', 'c', f'change-{i}')
        file = repo / 'example.txt'
        file.write_text('initial\n')
        git('add', file)
        git('commit', '-qm', 'Start change')
        file.write_text('amended\n')
        git('add', file)
        measure('amend', 'm')
        for name in ('ahead-behind-cache.json', 'line-stats-v1.json'):
            (repo / '.git' / 'stax' / name).unlink(missing_ok=True)
        measure('status cold', 'status', '--json')
        measure('status warm', 'status', '--json')
        measure('submit', 'ss', '--no-pr', '--yes')
        measure('sync plan', 'rs', '--dry-run')
        measure('sync', 'rs', '--restack', '--json')
    for label, rows in samples.items():
        median = statistics.median(ms for ms, _ in rows[1:])
        print(f'{label:14} {median:8.1f} ms  traced Git calls: {[n for _, n in rows[1:]]}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bin', type=Path, required=True)
    for name, default in [('files', 10000), ('refs', 1000), ('depth', 10), ('stack', 3),
                          ('worktrees', 0), ('runs', 3)]:
        parser.add_argument('--' + name, type=int, default=default)
    options = parser.parse_args()
    options.bin = options.bin.resolve(strict=True)
    if options.runs < 1 or min(options.files, options.refs, options.depth, options.stack, options.worktrees) < 0:
        parser.error('use nonnegative sizes and at least one run')
    with tempfile.TemporaryDirectory(prefix='stax-bench-') as directory:
        benchmark(Path(directory), options)
