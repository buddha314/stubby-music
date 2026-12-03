#!/usr/bin/env python3
"""Regression test for check_asset_layout.py: a broken reference is named, a good one passes."""
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_asset_layout  # noqa: E402


def main():
    with tempfile.TemporaryDirectory() as tmp:
        assets = Path(tmp)
        (assets / 'models' / 'crate').mkdir(parents=True)
        (assets / 'models' / 'crate' / 'crate.glb').write_bytes(b'glTF')
        (assets / 'sounds').mkdir()
        (assets / 'sounds' / 'wind.ogg').write_bytes(b'OggS')
        (assets / 'scene.bsn').write_text(
            '#Root\nSceneRoot("models/crate/crate.glb#Scene0")\n'
            'Emitter { source: "sounds/wind.ogg" }\n'
            'Label("not an asset")\n')
        (assets / 'loot.json').write_text('{"model": "models/crate/crate.glb", "count": 3}')
        assert check_asset_layout.check(assets) == [], check_asset_layout.check(assets)

        (assets / 'scene.bsn').write_text('SceneRoot("models/barrel/barrel.glb#Scene0")\n')
        (assets / 'loot.json').write_text('{"sound": "sounds/rain.ogg"}')
        (assets / 'broken.json').write_text('{ not json')
        errors = check_asset_layout.check(assets)
        assert 'scene.bsn: missing models/barrel/barrel.glb#Scene0' in errors, errors
        assert 'loot.json: missing sounds/rain.ogg' in errors, errors
        assert any(e.startswith('broken.json: not JSON') for e in errors), errors

    # Stubby: the generated floor is exempt; one folder per asset, no models/ or prefabs/.
    with tempfile.TemporaryDirectory() as tmp:
        assets = Path(tmp)
        (assets / 'scene.bsn').write_text('SceneRoot("generated/mudflat.glb#Scene0")\n')
        assert check_asset_layout.check(assets) == [], check_asset_layout.check(assets)
        (assets / 'crate').mkdir()
        (assets / 'crate' / 'crate.glb').write_bytes(b'glTF')
        assert check_asset_layout.stubby_layout(assets) == []
        (assets / 'crate' / 'barrel.glb').write_bytes(b'glTF')
        (assets / 'models').mkdir()
        errors = check_asset_layout.stubby_layout(assets)
        assert 'crate/barrel.glb: model must live in its asset folder' in errors, errors
        assert 'models/: split asset directory must not return' in errors, errors
    print('check_asset_layout regression: OK')


if __name__ == '__main__':
    main()
