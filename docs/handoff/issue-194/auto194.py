"""Real PIDPIPE -> PIDFITTING/PIDINSERT control protocol; synthetic only."""
import json, subprocess, os, sys, tempfile
from pathlib import Path

def helper(a=-1, b=4, name='helper_b', **extras):
    return dict(id=name, label='QA SYNTHETIC ONLY', geometry=[dict(kind='line', **{'from': [a, 0], 'to': [b, 0]})], ports=[dict(name='连接点' + str(n), at=[p, 0], type='equal', direction='bidir') for n, p in [(1, a), (2, b)]], **extras)

def catalog(*syms):
    return dict(standard='QA194_SYNTHETIC_ONLY', categories=[dict(id='valve', label='QA', symbols=syms)], symbol_type_map=[dict(symbol='PID_SYM_valve_' + s['id'], types=['VALVE']) for s in syms])

class Driver:

    def __init__(self, exe, lib, parent):
        self.home = Path(tempfile.mkdtemp(dir=parent)).resolve()
        env = dict(os.environ, HOME=str(self.home), XDG_CACHE_HOME=str(self.home), XDG_CONFIG_HOME=str(self.home), TMPDIR=str(self.home), RUST_MIN_STACK='67108864', ICED_TEST_BACKEND='tiny-skia')
        for key in ('USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'TMP', 'TEMP'):
            env[key] = str(self.home)
        if lib is not None:
            f = self.home / 'symbols.json'
            f.write_text(json.dumps(lib, ensure_ascii=False), encoding='utf-8')
            env['OCS_PID_SYMBOLS'] = str(f)
        else:
            env.pop('OCS_PID_SYMBOLS', None)
        self.stderr = open(self.home / 'stderr', 'w')
        self.seq = 0
        self.proc = subprocess.Popen([str(Path(exe).resolve()), '--serve'], env=env, cwd=self.home, stdout=subprocess.PIPE, stdin=subprocess.PIPE, stderr=self.stderr, text=True)
        assert json.loads(self.proc.stdout.readline())['ready']

    def q(self, op, **kw):
        self.seq += 1
        req = dict(op=op, protocol=1, client_id='qa194', request_id=f'qa194-{self.seq}', **kw)
        if op not in ['state', 'pid_summary', 'properties', 'documents']:
            s = self.q('state')
            req.update(document_id=s['document_id'], revision=s['revision'])
        self.proc.stdin.write(json.dumps(req) + '\n')
        self.proc.stdin.flush()
        res = json.loads(self.proc.stdout.readline())
        return res

    def run(self, cmd):
        return self.q('run', cmd=cmd)

    def draw(self, cmd, *pts):
        if cmd.startswith('PALETTE '):
            symbol = cmd.split(maxsplit=1)[1]
            assert self.run('PIDPALETTE')['ok']
            assert self.q('action', name='pid_palette', value='tab=valve')['ok']
            s = self.q('action', name='pid_palette', value='insert=' + symbol)
        else:
            s = self.q('start', cmd=cmd)
        assert s['ok'], (cmd, s)
        for p in pts:
            d = self.q('input', kind='point', point=list(p) + [0] if len(p) == 2 else p, space='wcs')
            assert d['ok'], (cmd, d)
        return self.q('input', kind='enter')

    def top(self):
        return self.run('PIDTOPOLOGY')['result']['topology']

    def objects(self):
        return self.q('pid_summary')['summary']['objects']

    def host(self, start=(0, 30), end=(100, 30), units=4, nps='2"'):
        assert self.q('new')['ok']
        self.run('PIDSCREEN editor')
        self.run('SETVAR INSUNITS ' + str(units))
        assert self.draw('PIDPIPE', (0, 0), (10, 0))['ok']
        assert self.draw('PIDPIPE run', start, end)['ok']
        if nps:
            self.run('PIDSETPROP L-1001-01 公称直径 ' + nps)

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.proc.stdin.close()
        self.proc.wait(timeout=10)
        self.stderr.close()
