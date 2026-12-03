#!/usr/bin/env python3
"""Every asset a scene or data file names must exist (reduce-release-size 2.2).

Ported from stubby-music's check: it reads every `.bsn` scene and `.json` file under
`assets/`, finds each string that names an asset file (a model, scene, texture or
sound, with an optional `#Label`), and fails naming the file and the reference when the
asset is not there. A broken reference otherwise shows up only as an empty spot or a
silent sound in the game, or not until a player hits it.

    python3 tools/check_asset_layout.py            # this game's assets/
    python3 tools/check_asset_layout.py <assets>   # another folder (tests)
"""
from pathlib import Path
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
EXTENSIONS = ('glb', 'gltf', 'bsn', 'png', 'jpg', 'jpeg', 'ktx2', 'ogg', 'wav', 'flac')
REFERENCE = re.compile(r'^[\w./-]+\.(?:' + '|'.join(EXTENSIONS) + r')(?:#[\w./-]+)?$')
QUOTED = re.compile(r'"([^"\n]+)"')


def references(value):
    """Asset references anywhere in parsed JSON."""
    if isinstance(value, str):
        if REFERENCE.fullmatch(value):
            yield value
    elif isinstance(value, dict):
        for key, child in value.items():
            yield from references(key)
            yield from references(child)
    elif isinstance(value, list):
        for child in value:
            yield from references(child)


def check(assets):
    errors = []
    for file in sorted(assets.rglob('*')):
        if not file.is_file():
            continue
        if file.suffix == '.json':
            try:
                refs = list(references(json.loads(file.read_text())))
            except json.JSONDecodeError as error:
                errors.append(f'{file.relative_to(assets)}: not JSON ({error})')
                continue
        elif file.suffix == '.bsn':
            refs = [s for s in QUOTED.findall(file.read_text()) if REFERENCE.fullmatch(s)]
        else:
            continue
        for ref in refs:
            path = ref.split('#', 1)[0]
            if not (assets / path).is_file():
                errors.append(f'{file.relative_to(assets)}: missing {ref}')
    return errors


def main():
    assets = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / 'assets'
    errors = check(assets)
    if errors:
        print('\n'.join(errors), file=sys.stderr)
        return 1
    print('Asset references resolve.')
    return 0


if __name__ == '__main__':
    sys.exit(main())
