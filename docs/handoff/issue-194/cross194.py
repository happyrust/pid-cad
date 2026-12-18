"""Separate verification: DXF XRECORD & XDATA via ezdxf; DWG via unchanged reader."""
import sys, json, subprocess, pathlib, ezdxf
if not __debug__:
    raise SystemExit('Assertions must be enabled')
root = pathlib.Path(sys.argv[1])
reader = None if sys.argv[2] == '--dxf-only' else pathlib.Path(sys.argv[2]).resolve()

def read(path):
    d = ezdxf.readfile(path)
    assert d.units == 4
    recs = [[z.value for z in x.tags] for x in d.objects.query('XRECORD') if any((k.value == 'key=PID_AUTHOR_TOPOLOGY' for k in x.tags))]
    assert len(recs) == 1
    t = json.loads(''.join(recs[0][2:]))
    assert t['version'] == 1

    def raw(h):
        return dict((z.value.split('=', 1) for z in d.entitydb[h].get_xdata('PID_AUTHOR') if z.code == 1000))
    assert len(t['pipe_runs']) == len(t['pipe_lines']) == 1
    run = t['pipe_runs'][0]
    line = t['pipe_lines'][0]
    assert raw(run['handle'])['owner'] == line['handle']
    assert run['tag'] in line['runs'] and run['line_tag'] == line['tag']
    segs = {x['handle']: x for x in t['pipe_segments']}
    assert set(run['segments']) == set(segs)
    assert len(t['fittings']) + 1 == len(segs)

    def pt(v):
        return [v.x, v.y]

    def chk(a, b):
        return len(a) == len(b) and all((abs(x - y) <= 1e-08 for x, y in zip(a, b)))
    seen = set()
    for h, s in segs.items():
        e = d.entitydb[h]
        assert e.dxftype() == 'LINE' and raw(h)['owner'] == run['handle']
        assert chk(pt(e.dxf.start), s['start']['point']) and chk(pt(e.dxf.end), s['end']['point'])
        assert json.loads(raw(h)['props'])['公称直径'] == '2"'
    for f in t['fittings']:
        h = f['handle']
        ins = d.entitydb[h]
        meta = raw(h)
        assert ins.dxftype() == 'INSERT' and meta['type'] == 'VALVE'
        assert meta['owner'] == run['handle'] and f['run_tag'] == run['tag'] and (meta['tag'] == f['tag']) and (f['tag'] not in seen)
        assert json.loads(meta['props'])['公称直径'] == run['props']['公称直径'] == '2"'
        seen.add(f['tag'])
        bl = d.blocks[ins.dxf.name]
        points = [pt(ins.matrix44().transform(q.dxf.location)) for q in bl if q.dxftype() == 'POINT']
        names = meta['ports'].split(',')
        assert len(points) == len(names) == len(set(f['ports'].values())) == 2
        for n, p in zip(names, points):
            sid = f['ports'][n]
            poss = [(s['handle'], s[k]['point']) for s in segs.values() for k in ('start', 'end') if s[k].get('peer') == h + ':' + n]
            assert len(poss) == 1 and poss[0][0] == sid and chk(poss[0][1], p), (path, n, p, poss)
    return t

def xread(path):
    raw = subprocess.check_output([str(reader), str(path)], stderr=subprocess.STDOUT, text=True)
    return json.loads(next((s.split('=', 1)[1] for s in raw.splitlines() if s.startswith('INSPECT194='))))
total = 0
pts = 0
for path in sorted(root.glob('*-dxf-1.dxf')):
    fn = path.name.removesuffix('dxf-1.dxf')
    a = read(path)
    b = read(root / (fn + 'dxf-2.dxf'))
    assert a == b
    if reader is not None:
        c = xread(root / (fn + 'dwg-1.dwg'))
        d = xread(root / (fn + 'dwg-2.dwg'))
        assert c == d and c['units'] == 4
        assert c['table'] == a, fn
        for f in a['fittings']:
            e = c['records'][f['handle']]
            assert len(e['geometry']['ports']) == 2
            for n, pr in zip(e['ports'].split(','), e['geometry']['ports']):
                z = [s[k]['point'] for s in a['pipe_segments'] for k in ('start', 'end') if s['handle'] == f['ports'][n] and s[k]['peer'] == f['handle'] + ':' + n]
                assert len(z) == 1 and all((abs(x - y) < 1e-08 for x, y in zip(pr, z[0])))
    total += 1
    pts += len(a['fittings']) * 2
assert total == 7 and pts == 18
factor = 4 if reader is not None else 2
print('verified', total, 'format', 'DXF + DWG' if reader else 'DXF only', 'files', factor * total, 'endpoints', factor * pts)
