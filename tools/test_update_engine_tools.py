#!/usr/bin/env python3
"""Regression tests for update_engine_tools.sh, on a scratch template and game.

- One run copies every file the template's list names, even when the game's own copy of
  the script has the older, shorter list (stubby-music needed two runs, 2026-11-27 and
  2026-12-03).
- Files come from a template commit, never its uncommitted working tree.
- --check changes nothing, lists what differs and why, and exits 1; 0 when current or
  when there is no template to compare with.
"""
from pathlib import Path
import re
import subprocess
import tempfile

SCRIPT = Path(__file__).resolve().parent / 'update_engine_tools.sh'
SELF = 'tools/update_engine_tools.sh'


def git(repo, *args):
    return subprocess.run(['git', '-C', str(repo), '-c', 'user.name=t', '-c', 'user.email=t@t',
                           *args], check=True, capture_output=True, text=True).stdout.strip()


def run(game, *args, env_home):
    return subprocess.run(['bash', str(game / SELF), *args], capture_output=True, text=True,
                          stdin=subprocess.DEVNULL,
                          env={'PATH': '/usr/bin:/bin', 'HOME': env_home})


def main():
    script = SCRIPT.read_text()
    listed = re.search(r'^shared=\(\n(.*?)^\)', script, re.S | re.M).group(1)
    shared = [line.strip() for line in listed.splitlines()
              if line.strip() and not line.strip().startswith('#')]
    newest = shared[-1]
    others = [f for f in shared if f not in (SELF, 'tools/test_engine_pins.py', newest)]
    assert len(others) >= 3
    with tempfile.TemporaryDirectory() as tmp:
        template, game = Path(tmp, 'template'), Path(tmp, 'game')
        # The template: this script and a stand-in for every other shared file (the pin
        # tests, which the script runs at the end, as a stand-in that passes).
        for name in shared:
            path = template / name
            path.parent.mkdir(parents=True, exist_ok=True)
            if name == SELF:
                path.write_text(script)
                path.chmod(0o755)
            elif name == 'tools/test_engine_pins.py':
                path.write_text('raise SystemExit(0)\n')
            else:
                path.write_text(f'template copy of {name}\n')
        git(template, 'init', '-q')
        git(template, 'add', '-A')
        git(template, 'commit', '-qm', 'template')
        # Uncommitted template work must not reach the game.
        (template / others[0]).write_text('unmerged experiment\n')

        # The game: last sync's script, whose list lacks the newest shared file.
        old = game / SELF
        old.parent.mkdir(parents=True)
        old.write_text(script.replace(f'    {newest}\n', '', 1))
        old.chmod(0o755)
        git(game, 'init', '-q')
        copy = run(game, str(template), env_home=tmp)
        assert copy.returncode == 0, copy.stderr
        assert (game / newest).is_file(), f'{newest} not copied in one run:\n{copy.stdout}{copy.stderr}'
        assert old.read_text() == script, 'the game kept its old update_engine_tools.sh'
        assert (game / others[0]).read_text() == f'template copy of {others[0]}\n', \
            'copied the template working tree, not its commit'
        assert (game / SELF).stat().st_mode & 0o111, 'lost the executable bit'

        # --check on a current game.
        (game / '.template-sync').write_text(git(template, 'rev-parse', 'HEAD') + '\n')
        git(game, 'add', '-A')
        git(game, 'commit', '-qm', 'synced')
        check = run(game, '--check', str(template), env_home=tmp)
        assert check.returncode == 0 and 'match the template' in check.stdout, check

        # The template changes one file; the game changes another (committed) and a third
        # (uncommitted).
        (template / others[0]).write_text('template v2\n')
        git(template, 'commit', '-qam', 'v2')
        (game / others[1]).write_text('game fix\n')
        git(game, 'commit', '-qam', 'local fix')
        (game / others[2]).write_text('work in progress\n')
        before = {f: (game / f).read_text() for f in shared}
        check = run(game, '--check', str(template), env_home=tmp)
        assert check.returncode == 1, check
        lines = {line.split()[0]: line for line in check.stdout.splitlines() if line.startswith('  ')}
        assert 'changed in the template' in lines[others[0]], check.stdout
        assert 'changed here since the last sync' in lines[others[1]], check.stdout
        assert 'uncommitted' in lines[others[2]], check.stdout
        assert 'tools/update_engine_tools.sh' in check.stdout and 'Copy them' not in check.stdout
        assert before == {f: (game / f).read_text() for f in shared}, '--check changed files'

        # No template beside the game: a note, not a failure.
        check = run(game, '--check', str(Path(tmp, 'nowhere')), env_home=tmp)
        assert check.returncode == 0 and 'skipped' in check.stdout, check
    print('update_engine_tools regression: OK')


if __name__ == '__main__':
    main()
