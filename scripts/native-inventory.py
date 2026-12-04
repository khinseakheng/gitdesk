"""Read the complete Cargo lockfile; never claim uncached platform licenses exist."""
import hashlib
import json
import os
import pathlib
import tomllib

lockpath = pathlib.Path('src-tauri/Cargo.lock')
if not lockpath.is_file():
    print(json.dumps({'included': False, 'complete': False, 'components': [], 'dependencies': [], 'missing': ['Desktop Cargo.lock unavailable'], 'notices': []}))
    raise SystemExit(0)

lockbytes = lockpath.read_bytes()
lock = tomllib.loads(lockbytes.decode('utf-8'))
registry = pathlib.Path(os.environ.get('CARGO_HOME', pathlib.Path.home() / '.cargo')) / 'registry' / 'src'
components, dependencies, missing, notices = [], [], [], []
packages = lock['package']
identifiers = {(p['name'], p['version']): f"pkg:cargo/{p['name']}@{p['version']}" for p in packages}
for package in packages:
    name, version = package['name'], package['version']
    identifier = identifiers[(name, version)]
    component = {'type': 'library', 'bom-ref': identifier, 'name': name, 'version': version, 'purl': identifier}
    if 'checksum' in package:
        component['hashes'] = [{'alg': 'SHA-256', 'content': package['checksum']}]
    if 'source' in package:
        candidates = sorted(registry.glob(f"*/{name}-{version}"))
    else:
        candidates = [pathlib.Path('src-tauri/core' if name == 'gitdesk-core' else 'src-tauri')]
    manifest = None
    root = None
    for candidate in candidates:
        try:
            parsed = tomllib.loads((candidate / 'Cargo.toml').read_text())['package']
            if parsed['name'] == name and parsed['version'] == version:
                root, manifest = candidate.resolve(), parsed
                break
        except (OSError, KeyError, tomllib.TOMLDecodeError):
            continue
    texts = []
    if manifest:
        license_id = manifest.get('license')
        if isinstance(license_id, str):
            component['licenses'] = [{'expression': license_id.replace('/', ' OR ')}]
            component['properties'] = [{'name': 'gitdesk:declared-cargo-license', 'value': license_id}]
        else:
            missing.append(f'{name}@{version}: license metadata')
        files = sorted({p for p in root.iterdir() if p.name.lower().startswith(('license', 'licence', 'copying', 'notice'))})
        if manifest.get('license-file'):
            files.append(root / manifest['license-file'])
        for file in files:
            resolved = file.resolve()
            if not resolved.is_relative_to(root) or not resolved.is_file() or resolved.stat().st_size > 1024 * 1024:
                continue
            try:
                texts.append(f'{file.name}\n{resolved.read_text()}')
            except (OSError, UnicodeError):
                continue
        if texts:
            notices.append(f"===== {name}@{version} ({manifest.get('license', 'NOASSERTION')}) =====\n" + '\n\n'.join(texts))
        else:
            missing.append(f'{name}@{version}: notice text')
    else:
        missing.append(f'{name}@{version}: source/metadata/notices not cached')
    components.append(component)
    refs = []
    for dependency in package.get('dependencies', []):
        parts = dependency.split()
        matches = [ref for (depname, depversion), ref in identifiers.items() if depname == parts[0] and (len(parts) == 1 or depversion == parts[1])]
        if len(matches) != 1:
            raise ValueError(f'Ambiguous lockfile dependency: {name}: {dependency}')
        refs.extend(matches)
    dependencies.append({'ref': identifier, 'dependsOn': sorted(set(refs))})

print(json.dumps({'included': True, 'complete': not missing, 'lockfileSha256': hashlib.sha256(lockbytes).hexdigest(), 'components': components, 'dependencies': dependencies, 'missing': missing, 'notices': notices}))
