"""Exercise a real application via --serve and compare independent fresh reads.
No pre-assembled topology, fake category approvals, GUI automation or installation.
"""
import argparse, hashlib, json, subprocess, tempfile, math
from pathlib import Path
from auto194 import Driver, catalog, helper
P1, P2, NOM = ('连接点1', '连接点2', '2"')

def exact(*s, span=5.0, angle=0, nominal=NOM):
    lib = catalog(*s)
    lib['inline_mm'] = [dict(block='PID_SYM_valve_' + item['id'], nominal=nominal, angle_deg=angle, span_mm=span) for item in s]
    return lib

def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def inspect(exe, p):
    raw = subprocess.check_output([str(exe), str(p)], text=True, stderr=subprocess.STDOUT)
    return json.loads(next((line.split('=', 1)[1] for line in raw.splitlines() if line.startswith('INSPECT194='))))

def close(a, b):
    return len(a) == len(b) and all((math.isclose(x, y, rel_tol=0, abs_tol=1e-08) for x, y in zip(a, b)))

def check(x, sy, centers, reverse=False):
    t = x['table']
    r = x['records']
    assert x['units'] == 4
    assert len(t['pipe_lines']) == len(t['pipe_runs']) == 1
    assert len(t['pipe_segments']) == len(centers) + 1 and len(t['fittings']) == len(centers)
    line = t['pipe_lines'][0]
    run = t['pipe_runs'][0]
    assert line['runs'] == [run['tag']] and run['line_tag'] == line['tag']
    assert r[run['handle']]['owner'] == line['handle']
    assert run['props']['公称直径'] == r[run['handle']]['props']['公称直径'] == NOM
    segments = {s['handle']: s for s in t['pipe_segments']}
    assert sorted(segments) == sorted(run['segments']) and len(segments) == len(centers) + 1
    endpoints = {}
    outer = []
    refs = set()
    for h, seg in segments.items():
        f = r[h]
        g = f['geometry']
        assert f['kind'] == 'PIPE_SEGMENT' and f['role'] == 'pipe_segment' and (f['owner'] == run['handle'])
        assert f['props']['公称直径'] == NOM and seg['run_tag'] == run['tag']
        assert (g['from'][0] > g['to'][0]) == reverse and g['from'][0] != g['to'][0]
        for end, v in [('start', 'from'), ('end', 'to')]:
            p = seg[end]['point']
            peer = seg[end]['peer']
            assert close(g[v], p + [0]) and p[1] == 30
            if peer:
                assert peer not in endpoints
                endpoints[peer] = (h, p)
            else:
                outer.append(p)
    assert sorted(outer) == [[0, 30], [100, 30]]
    assert len(endpoints) == 2 * len(centers)
    receipt = []
    for fit, center in zip(t['fittings'], centers):
        h = fit['handle']
        o = r[h]
        g = o['geometry']
        assert fit['run_tag'] == run['tag'] and o['owner'] == run['handle']
        assert o['kind'] == 'VALVE' and o['role'] == 'fitting' and (o['tag'] == fit['tag']) and o['tag']
        assert o['props'] == {'公称直径': NOM}, o['props']
        assert fit['fitting_type'] == sy['id'] and g['block'] == 'PID_SYM_valve_' + sy['id']
        assert o['ports'] == ','.join((p['name'] for p in sy['ports']))
        assert g['angle'] == 0 and g['scale'] == [1, 1] and close(g['at'], [center, 30, 0])
        assert len(g['ports']) == len(fit['ports']) == len(set(fit['ports'].values())) == 2
        for p, port in zip(sy['ports'], g['ports']):
            key = h + ':' + p['name']
            seg, point = endpoints[key]
            refs.add(key)
            assert fit['ports'][p['name']] == seg
            assert close(port, [center + p['at'][0], 30]) and close(point, port)
            receipt.append({'name': p['name'], 'point': port, 'segment': seg, 'fitting': h})
    assert refs == set(endpoints)
    return receipt

def save(d, p):
    assert not p.exists()
    z = d.q('save', path=str(p))
    assert z.get('ok') and p.exists(), z

def fresh(d, p):
    z = d.q('open', path=str(p))
    assert z.get('ok'), z

def run(a):
    root = Path(tempfile.mkdtemp(dir=a.out)).resolve()
    print('out', root, flush=True)
    report = dict(base='94dc348082b4fe8b071d06ed48bfbdaa44e40c56', native_asset=False, source='Synthetic QA via real --serve commands, independent CAD readback', success=[], rejected=[], legacy=[])

    def dump():
        (root / 'report.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')

    def test_legacy(exe):
        with Driver(exe, exact(helper()), root) as d:
            d.host()
            assert d.draw('PIDFITTING helper_b', (40, 30))['ok']
            p = root / 'before.dwg'
            save(d, p)
        pre = inspect(a.reader, p)
        parts = pre['table']['pipe_segments']
        g = pre['records'][pre['table']['fittings'][0]['handle']]['geometry']
        real = g['ports']
        observed = [parts[0]['end']['point'], parts[1]['start']['point']]
        assert real == [[39, 30], [44, 30]] and observed == [[34, 30], [46, 30]]
        with Driver(exe, exact(helper()), root) as d:
            d.host()
            assert d.draw('PALETTE valve/helper_b', (40, 30))['ok']
            pp = root / 'before-palette.dwg'
            save(d, pp)
        ui = inspect(a.reader, pp)
        ui_table = ui['table']
        inserts = [e for e in ui['records'].values() if e['kind'] == 'VALVE']
        assert len(ui_table['pipe_segments']) == 1 and (not ui_table['fittings']) and (len(inserts) == 1)
        report['before_palette'] = {'authored_inserts': 1, 'segments': 1, 'fittings': 0, 'sha256': sha(pp)}
        report['before'] = {'actual_points': real, 'split': observed, 'sha256': sha(p)}
        dump()
    if a.baseline:
        test_legacy(a.baseline)
    if not a.exe:
        return

    def good(name, cmd='PIDFITTING helper_b', reverse=False, sy=None, span=5, centers=(40,), ext='dwg'):
        sy = sy or helper()
        lib = exact(sy, span=span)
        p = root / (name + '-1.' + ext)
        p2 = root / (name + '-2.' + ext)
        with Driver(a.exe, lib, root) as d:
            d.host(*([(100, 30), (0, 30)] if reverse else []))
            for c in centers:
                o = d.draw(cmd, (c, 30))
                assert o.get('ok') and o.get('result', {}).get('added') == 2, (name, o)
            active = d.top()
            save(d, p)
        first = inspect(a.reader, p)
        assert first['table'] == active
        rec = check(first, sy, centers, reverse)
        with Driver(a.exe, lib, root) as d:
            fresh(d, p)
            assert d.top() == active
            save(d, p2)
        second = inspect(a.reader, p2)
        rec2 = check(second, sy, centers, reverse)
        assert rec == rec2 and first == second, (name, 'cold re-save divergence')
        report['success'].append(dict(case=name, cmd=cmd, format=ext, reverse=reverse, verified=rec, first=sha(p), second=sha(p2), fresh_reads=2))
        dump()
        print('pass', name, flush=True)
    for ext in ['dwg', 'dxf']:
        good('normal-' + ext, ext=ext)
        good('insert-entry-' + ext, cmd='PIDINSERT PID_SYM_valve_helper_b', ext=ext)
        good('palette-entry-' + ext, cmd='PALETTE valve/helper_b', ext=ext)
        good('reverse-host-' + ext, reverse=True, ext=ext)
        sy = helper()
        sy['ports'].reverse()
        sy['ports'][0]['name'] = 'right'
        sy['ports'][1]['name'] = 'left'
        good('reverse-definition-' + ext, sy=sy, ext=ext)
        good('three-inserts-' + ext, centers=(65, 25, 85), ext=ext)
        good('numerical-only-889-' + ext, sy=helper(-1, 7.89), span=8.89, ext=ext)

    def reject(name, code, *, lib=None, host=None, pt=(40, 30), extra=None, cmd='PIDFITTING helper_b', stale=None, mutate=None):
        lib = lib or exact(helper())
        host = host or {}
        with Driver(a.exe, lib, root) as d:
            if stale:
                fresh(d, root / stale)
            else:
                d.host(**host)
            if extra:
                assert d.draw('PIDPIPE run', *extra)['ok']
            if mutate == 'move-segment':
                assert d.q('select', handles=[d.top()['pipe_segments'][0]['handle']])['ok']
                assert d.q('start', cmd='MOVE')['ok']
                for q in [[0, 0, 0], [0, 2, 0]]:
                    assert d.q('input', kind='point', space='wcs', point=q)['ok']
            if mutate == 'erase-owner':
                assert d.q('select', handles=[d.top()['pipe_lines'][0]['handle']])['ok']
                assert d.run('ERASE')['ok']
            before = d.top()
            p = d.home / 'reject-before.dxf'
            save(d, p)
            if cmd.startswith('PIDSETPROP '):
                r = d.run(cmd)
            elif cmd == 'batch':
                r = d.q('pid_insert_batch', symbol='helper_b', points=[[40, 30, 0], [60, 30, 0]])
            else:
                r = d.draw(cmd, pt)
            after = d.top()
            pp = d.home / 'reject-after.dxf'
            save(d, pp)
            assert before == after and inspect(a.reader, p) == inspect(a.reader, pp), (name, 'drawing changed')
            assert not r['ok'] and (code in json.dumps(r) or (code == 'PIDSETPROP' and 'INLINE_DIAMETER_LOCKED' in json.dumps(r))), (name, code, r)
            report['rejected'].append(dict(case=name, code=code, topology_and_authored_geometry_unchanged=True))
            dump()
            print('rejected', name, code, flush=True)
    for n, u in [('absent-unit', 0), ('meters', 6), ('inches', 1)]:
        reject(n, 'INLINE_MM_REQUIRED', host=dict(units=u))
    for n, v in [('missing', None), ('numeric-2', '2'), ('other-inch', '3/4"'), ('guessed-dn', 'DN50')]:
        reject('diameter-' + n, 'INLINE_DIAMETER', host=dict(nps=v))
    reject('insert-invalid', 'INLINE_DIAMETER', cmd='PIDINSERT helper_b', host=dict(nps=None))
    reject('palette-invalid', 'INLINE_DIAMETER', cmd='PALETTE valve/helper_b', host=dict(nps=None))
    reject('batch-no-bypass', 'INLINE_HOST_REQUIRED', cmd='batch')
    reject('within-endpoint-tolerance', 'INLINE_TOO_CLOSE', lib=exact(helper(-1e-07, 4.9999999)), pt=(5e-07, 30))
    reject('near-left', 'INLINE_TOO_CLOSE', pt=(0.5, 30))
    reject('near-right', 'INLINE_TOO_CLOSE', pt=(97, 30))
    reject('zero-length-first', 'INLINE_TOO_CLOSE', pt=(1, 30))
    reject('zero-length-last', 'INLINE_TOO_CLOSE', pt=(96, 30))
    reject('at-left', 'INLINE_TOO_CLOSE', pt=(0, 30))
    reject('off-axis', 'INLINE_AXIS', pt=(40, 30.2))
    reject('no-host', 'INLINE_NO_HOST', pt=(40, 34))
    reject('vertical', 'INLINE_AXIS', host=dict(start=(40, 0), end=(40, 60)))
    reject('sloping', 'INLINE_AXIS', host=dict(start=(0, 10), end=(100, 60)))
    reject('overlapping', 'INLINE_AMBIGUOUS', extra=((20, 30), (70, 30)))
    reject('crossing-under-right-port', 'INLINE_AMBIGUOUS', extra=((44, 10), (44, 50)))
    reject('same-name-stale-port', 'INLINE_STALE_BLOCK', lib=exact(helper(-2, 3)), stale='normal-dwg-1.dwg', pt=(65, 30))
    reject('nominal-span-mismatch', 'INLINE_PORTS', lib=exact(helper(), span=8.89))
    reject('unsupported-angle', 'INLINE_PROFILE', lib=exact(helper(), angle=270))
    reject('scaled-symbol', 'INLINE_PROFILE', lib=exact(helper(default_scale=2)))
    for n, change in [('reducing', {'type': 'reducing'}), ('blind', {'type': 'blind'}), ('directed', {'direction': 'out'}), ('misaligned', {'at': [4, 0.01]}), ('reserved-name', {'name': 'x:2'}), ('zero-span', {'at': [-1, 0]})]:
        s = helper()
        s['ports'][1].update(change)
        reject(n, 'INLINE_PORTS', lib=exact(s))
    s = helper()
    s['ports'].pop()
    reject('one-port', 'INLINE_PORTS', lib=exact(s))
    s = helper()
    s['ports'].append(dict(s['ports'][1], name='x'))
    reject('third-port', 'INLINE_PORTS', lib=exact(s))
    s = helper()
    s['geometry'].append(dict(kind='circle', center=[0, 0], radius=1))
    reject('non-line-mix', 'INLINE_STROKES', lib=exact(s))
    s = helper()
    s['geometry'].append({'kind': 'line', 'from': [0, 0], 'to': [0, 0]})
    reject('degenerate-line', 'INLINE_STROKES', lib=exact(s))
    reject('moved-segment', 'INLINE_GEOMETRY', mutate='move-segment')
    reject('deleted-parent-line', 'INLINE_HOST', mutate='erase-owner')
    lib = exact(helper())
    lib['symbol_type_map'][0]['types'] = ['UNMAPPED_TEST']
    reject('unverified-type', 'INLINE_PROFILE', lib=lib)
    lib = exact(helper())
    lib['symbol_type_map'][0]['types'].append('VALVE_EXTRA')
    reject('ambiguous-type', 'INLINE_PROFILE', lib=lib)
    reject('valve-diameter-edit','PIDSETPROP',cmd='PIDSETPROP V-1001 公称直径 3/4"',stale='normal-dwg-1.dwg')
    reject('run-diameter-edit','PIDSETPROP',cmd='PIDSETPROP L-1001-01 公称直径 3/4"',stale='normal-dxf-1.dxf')
    reject('non-planar-point', 'INLINE_HOST', pt=(40, 30, 0.25))
    if a.baseline:
        # This deliberately corrupt control is authored through actual public
        # property edits with the old binary, never by rewriting a topology table.
        bad = root / 'stale-nps-controlled.dwg'
        with Driver(a.baseline, exact(helper()), root) as d:
            fresh(d, root / 'normal-dwg-1.dwg')
            assert d.run('PIDSETPROP V-1001 公称直径 3/4"')['ok']
            save(d, bad)
        stale_data = inspect(a.reader, bad)
        vh = stale_data['table']['fittings'][0]['handle']
        assert stale_data['records'][vh]['props']['公称直径'] == '3/4"'
        try:
            check(stale_data, helper(), (40,))
        except AssertionError:
            pass
        else:
            raise AssertionError('independent check accepted a wrong diameter')
        reject('external-diameter-drift', 'INLINE_DIAMETER', pt=(65,30), stale=bad.name)
    for name, lib, key in [('builtin', None, 'gate_valve'), ('unregistered', catalog(helper()), 'helper_b')]:
        with Driver(a.exe, lib, root) as d:
            d.host()
            assert d.draw('PIDFITTING ' + key, (40, 30))['ok']
            t = d.top()['pipe_segments']
            xs = [t[0]['end']['point'][0], t[1]['start']['point'][0]]
            assert xs == ([24, 56] if lib is None else [34, 46])
            report['legacy'].append(dict(case=name, unchanged=True, old_split=xs))
    dump()
    print('verified', len(report['success']), len(report['rejected']), len(report['legacy']))
if __name__ == '__main__':
    if not __debug__:
        raise SystemExit('Do not disable assertions')
    p = argparse.ArgumentParser()
    p.add_argument('--reader', type=Path, required=True)
    p.add_argument('--baseline', type=Path)
    p.add_argument('--exe', type=Path)
    p.add_argument('--out', type=Path, required=True)
    args = p.parse_args()
    assert args.exe or args.baseline
    run(args)
