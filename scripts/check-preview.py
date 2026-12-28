"""Developer-only A/B audit of full, fine external CAD previews (NumPy + Pillow).

Use separate, empty --cad-cache directories. This deliberately rejects ambiguous
cache contents and changes of framing: those need a separate manual review.
No file names, source labels or face ordinals are assumed.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path
import struct

import numpy as np
from PIL import Image


# fanshape-core/external/preview.rs: triangle XYZ f64, corner normals f32.
ROW = np.dtype([('xyz', '<f8', (3, 3)), ('normal', '<f4', (3, 3))])


def require(condition, message):
    if not condition:
        raise ValueError(message)


def block(path):
    data = path.read_bytes()
    digest = hashlib.sha256()
    for name in (path.parent.parent.name, path.parent.name, path.name):
        digest.update(name.encode())
    digest.update(memoryview(data)[32:])
    require(data[:32] == digest.digest(), f'invalid cache block: {path}')
    return data[32:]


def only(paths):
    paths = list(paths)
    require(len(paths) == 1, f'expected one cache generation, got {paths}')
    return paths[0]


def mesh(directory, key, diag):
    source = diag.get('final_mesh', {}).get('source')
    if diag.get('selected') or source == 'ordinary_local':
        pattern = f'local-v*-{key}-*' if source == 'ordinary_local' else f'recovery-v*-{key}'
        data = block(only(directory.glob(pattern)))
        size, = struct.unpack_from('<Q', data)
        data = data[8 + size:]
    else:
        choices = []
        for path in sorted(directory.glob(f'mesh-{key}-*')):
            data = block(path)
            if data == b'unmeshed':
                continue
            error, = struct.unpack_from('<d', data, 16)
            choices.append((error if error >= 0 else math.inf, data))
            if 0 <= error <= 0.05:
                break
        if not choices:
            return None
        data = min(choices, key=lambda pair: pair[0])[1]
    require(len(data) > 24 and (len(data)-24) % ROW.itemsize == 0, 'invalid mesh size')
    return np.frombuffer(data, dtype=ROW, offset=24)


def rim(rows):
    # Use original coordinate bits, not a geometric welding tolerance. Every
    # non-boundary segment must occur exactly twice in opposite directions.
    edges = Counter()
    for tri in rows['xyz']:
        for i in range(3):
            a, b = tri[i].tobytes(), tri[(i+1) % 3].tobytes()
            edges[a, b] += 1
    require(all(n == 1 and a != b for (a, b), n in edges.items()), 'invalid oriented edges')
    return {edge for edge in edges if edge[::-1] not in edges}


def changed_faces(before, after, diag):
    evidence = diag['final_mesh']['evidence']
    require(evidence and evidence['rebuilt'], 'mesh changed without final evidence')
    i = j = 0
    for face in evidence['rebuilt']:
        info = face['analysis']
        require(0 <= info['spatial_sample_mm'] <= 0.05 and
                0 <= info['uv_interpolation_mm'] <= 0.05 and
                0 <= face['estimated_mm'] <= 0.05 < info['before_mm'], 'unproven refinement')
        start = info['triangle_offset']
        end = start + face['triangles']
        a = i + start - j
        b = a + face['triangles'] - info['added_triangles']
        require(j <= start < end <= len(after) and i <= a < b <= len(before), 'invalid face range')
        require(before[i:a].tobytes() == after[j:start].tobytes(), 'change outside rebuilt faces')
        pair = before[a:b], after[start:end]
        require(rim(pair[0]) == rim(pair[1]), 'boundary changed')
        counts = [Counter(row.tobytes() for row in chunk) for chunk in pair]
        for side in (0, 1):
            delta = counts[side] - counts[1-side]
            if delta:
                yield np.frombuffer(b''.join(delta.elements()), dtype=ROW)['xyz']
        i, j = b, end
    require(before[i:].tobytes() == after[j:].tobytes(), 'change past final rebuilt face')


def unit(v):
    return np.asarray(v) / np.linalg.norm(v)


def axes(camera):
    directions = [camera['direction']] if camera else [(0,-1,0), (1,0,0), (0,0,1), (1,-1,0.85)]
    for index, direction in enumerate(directions):
        d = unit(direction)
        up = (camera or {}).get('up', (0,1,0) if abs(d[2]) > 0.999 else (0,0,1))
        right = unit(np.cross(up, d))
        yield index, np.column_stack((right, np.cross(right, d)))


def compare_pixels(files, camera, lo, hi, changes):
    left, right = (np.array(Image.open(path).convert('RGB')) for path in files)
    require(left.shape == right.shape and left.shape[0] == left.shape[1], 'image dimensions differ')
    diff = np.any(left != right, axis=2)
    side = len(diff) if camera else (len(diff)+1)//2
    mask = np.zeros_like(diff)
    for i, basis in axes(camera):
        offset = (len(diff)-side)*np.array([i%2, i//2])
        center = np.array(camera['center']) @ basis if camera else (hi[i]+lo[i])/2
        span = camera['span'] if camera else np.max(hi[i]-lo[i])/0.82
        for xyz in changes:
            screen = (xyz @ basis - center)*(side/span) + side*0.5
            # Include the immediate depth/normal contour neighbourhood. Clip
            # inside the current viewport so changes cannot excuse another view.
            low = np.clip(np.floor(screen.min(axis=1)).astype(int)-1, 0, side)+offset
            high = np.clip(np.ceil(screen.max(axis=1)).astype(int)+1, 0, side)+offset
            for (x0, y0), (x1, y1) in zip(low, high):
                mask[y0:y1, x0:x1] = True
    outside = np.count_nonzero(diff & ~mask)
    print(f'{"fixed" if camera else "quad"}: {diff.sum()} changed RGB pixels; {outside} outside projected changes')
    require(outside == 0, 'unexpected pixel difference')


def audit(args):
    reports = [json.loads(path.read_bytes()) for path in args.receipts]
    for r in reports:
        require(r['mode'] == 'preview' and not r['verified'] and not r['partial'] and
                not r['source_path'] and r['quality']['target_mm'] == 0.05 and
                r['selected'] == r['total'], 'expected unfiltered fine preview')
    for field in ('asset', 'total', 'failures', 'meshed'):
        require(reports[0][field] == reports[1][field], f'{field} changed, review separately')
    digest = reports[0]['asset']['sha256']
    old, new = [only(p.parent for p in root.rglob('index') if digest in p.parent.name) for root in args.caches]
    for pattern in ('index', 'shape-*', 'mesh-*'):
        names = {p.name for p in old.glob(pattern)}
        require(names and names == {p.name for p in new.glob(pattern)}, f'{pattern} inventory changed')
        for name in names:
            require(block(old/name) == block(new/name), f'{name} not identical')
        print(f'{pattern}: {len(names)} identical payloads')
    locations = defaultdict(list)
    for i, item in enumerate(json.loads(block(new/'index'))['entries'], 1):
        matrix = np.array(item['location']) if item['definition'] else np.eye(4)[:3]
        locations[item['definition'] or i].append(matrix)
    diag = [{d['definition']: d for d in r['mesh_diagnostics']} for r in reports]
    basis = np.column_stack([matrix for _, matrix in axes(None)])
    lo = np.full((2, 4, 2), math.inf)
    hi = -lo.copy()
    changes = []
    totals = [0, 0]
    for key, poses in locations.items():
        a = mesh(old, key, diag[0].get(key, {}))
        b = mesh(new, key, diag[1].get(key, {})) if key in diag[0] or key in diag[1] else a
        if a is None or b is None:
            require(a is b, 'mesh availability changed')
            continue
        if a is not b and a.tobytes() != b.tobytes():
            for xyz in changed_faces(a, b, diag[1][key]):
                changes.extend(xyz @ m[:, :3].T + m[:, 3] for m in poses)
            print(f'checked face boundaries and untouched regions: definition {key}')
        for side, data in enumerate((a, b)):
            totals[side] += len(data)*len(poses)
            if side and a is b:
                continue
            for m in poses:
                pts = data['xyz'].reshape(-1, 3) @ (m[:, :3].T @ basis) + m[:, 3] @ basis
                target = slice(None) if a is b else side
                lo[target] = np.minimum(lo[target], pts.min(axis=0).reshape(4, 2))
                hi[target] = np.maximum(hi[target], pts.max(axis=0).reshape(4, 2))
    require(totals == [r['quality']['triangles'] for r in reports], 'candidate reconstruction mismatch')
    require(np.array_equal(lo[0], lo[1]) and np.array_equal(hi[0], hi[1]), 'auto frame changed')
    compare_pixels(args.quad, None, lo[0], hi[0], changes)
    compare_pixels(args.fixed, json.loads(args.camera), lo[0], hi[0], changes)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ('caches', 'receipts', 'quad', 'fixed'):
        parser.add_argument('--'+field, type=Path, nargs=2, required=True, metavar=('OLD', 'NEW'))
    parser.add_argument('--camera', required=True, help='same direction, center, span and optional up JSON as --preview')
    audit(parser.parse_args())
