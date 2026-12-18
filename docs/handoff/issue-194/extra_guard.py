"""Local smoke tests for the boundary of the opt-in profile only."""
import sys
if not __debug__:
    raise SystemExit('Do not disable assertions')
from verify194 import Driver, helper, exact, save, inspect, NOM, check
exe, reader, root = sys.argv[1:]

def prop(data, h):
    return data['records'][h]['props']['公称直径']
with Driver(exe, exact(helper()), root) as d:
    assert d.q('new')['ok']
    assert d.run('PIDSCREEN editor')['ok']
    assert d.run('SETVAR INSUNITS 4')['ok']
    assert d.draw('PIDPIPE', (0, 0), (10, 0))['ok']
    assert d.run('PIDSETPROP L-1001 公称直径 2"')['ok']
    assert d.draw('PIDPIPE run', (0, 30), (100, 30))['ok']
    t = d.top()
    assert t['pipe_runs'][0]['props']['公称直径'] == NOM and (not t['pipe_runs'][0]['overrides'])
    assert d.draw('PALETTE valve/helper_b', (40, 30))['ok']
    t = d.top()
    p = d.home / 'first.dxf'
    save(d, p)
    c = d.run('PIDSETPROP L-1001 公称直径 3/4"')
    print('parent edit', c['ok'], c.get('error'))
    assert not c['ok'] and d.top() == t
    assert d.q('select', handles=[t['pipe_segments'][0]['handle']])['ok']
    c = d.run('PIDSETPROP 公称直径 3/4"')
    print('segment edit', c['ok'], c.get('error'))
    assert not c['ok'] and d.top() == t
    q = d.home / 'second.dxf'
    save(d, q)
    a = inspect(reader, p)
    b = inspect(reader, q)
    assert a == b
    check(b, helper(), (40,))
    print('Inherited line, segment, owner and fitting are unchanged')
with Driver(exe, exact(helper()), root) as d:
    d.host()
    assert d.draw('PALETTE valve/helper_b', (40, 30))['ok']
    assert d.run('PIDSETPROP L-1001 公称直径 3/4"')['ok']
    assert d.draw('PIDPIPE run', (0, 60), (100, 60))['ok']
    assert d.run('PIDSETPROP L-1001-02 公称直径 1/2"')['ok']
    p = d.home / 'other.dwg'
    save(d, p)
    x = inspect(reader, p)
    t = x['table']
    assert prop(x, t['pipe_lines'][0]['handle']) == '3/4"'
    assert prop(x, t['pipe_runs'][0]['handle']) == NOM
    assert prop(x, t['pipe_runs'][1]['handle']) == '1/2"'
    assert prop(x, t['fittings'][0]['handle']) == NOM
    print('Manual run override retained; unrelated run still editable')
