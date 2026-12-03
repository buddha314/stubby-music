#!/usr/bin/env python3
"""Regression test for update_engine_tools.sh: one run copies every file the template's
list names, even when the game's own copy of the script has the older, shorter list.

Before the script updated itself first, a grown list needed a second run (stubby-music,
2026-11-27 and 2026-12-03): the first copied only the files the old list knew.
"""
from pathlib import Path
import re
import subprocess
import tempfile

SCRIPT = Path(__file__).resolve().parent / 'update_engine_tools.sh'


def git(repo, *args):
    subprocess.run(['git', '-C', str(repo), *args], check=True, capture_output=True)


def main():
    script = SCRIPT.read_text()
    listed = re.search(r'^shared=\(\n(.*?)^\)', script, re.S | re.M).group(1)
    shared = [line.strip() for line in listed.splitlines()
              if line.strip() and not line.strip().startswith('#')]
    newest = shared[-1]
    assert newest != 'tools/update_engine_tools.sh'
    with tempfile.TemporaryDirectory() as tmp:
        template, game = Path(tmp, 'template'), Path(tmp, 'game')
        # The template: this script and a stand-in for every other shared file (the pin
        # tests, which the script runs at the end, as a stand-in that passes).
        for name in shared:
            path = template / name
            path.parent.mkdir(parents=True, exist_ok=True)
            if name == 'tools/update_engine_tools.sh':
                path.write_text(script)
                path.chmod(0o755)
            elif name == 'tools/test_engine_pins.py':
                path.write_text('raise SystemExit(0)\n')
            else:
                path.write_text(f'template copy of {name}\n')
        git(template, 'init', '-q')
        git(template, 'add', '-A')
        git(template, '-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-qm', 'template')
        # The game: last sync's script, whose list lacks the newest shared file.
        old = game / 'tools/update_engine_tools.sh'
        old.parent.mkdir(parents=True)
        old.write_text(script.replace(f'    {newest}\n', '', 1))
        old.chmod(0o755)
        git(game, 'init', '-q')
        run = subprocess.run(['bash', str(old), str(template)], capture_output=True, text=True,
                             env={'PATH': '/usr/bin:/bin', 'HOME': tmp})
        assert run.returncode == 0, run.stderr
        assert (game / newest).is_file(), f'{newest} not copied in one run:\n{run.stdout}{run.stderr}'
        assert old.read_text() == script, 'the game kept its old update_engine_tools.sh'
    print('update_engine_tools regression: OK')


if __name__ == '__main__':
    main()
