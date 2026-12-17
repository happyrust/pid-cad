"""Replay #182 on a throwaway archive of the public version. No installation, no writes to the repository."""
import argparse,hashlib,os,re,shutil,subprocess,sys,tempfile,zipfile
from pathlib import Path
HERE=Path(__file__).resolve().parent
REV='94dc348082b4fe8b071d06ed48bfbdaa44e40c56'
SEED_SHA='8cccc7342c74af3acd2c6b25669554827c8521baf8b0e85444732667cbc2decf'
FILES={'exploded':'b68fa78217095e81015b52405d677b48dafec953e3aebf940d209c902d4a565b',
       'symbols':'27b3dec252c0a0d88b53648b3319786557e0c30abbd4de68464ea9801c9140ed'}
def check(path,sha):
    if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest()!=sha:
        raise SystemExit('File not found or hash mismatch: '+str(path))
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('repo',type=Path,help='Existing pid-cad Git checkout containing '+REV)
    parser.add_argument('--seed',type=Path,help='Local pid-parse fdb16db test-file/export-test/publish-data/A01/A01.pid (hash checked).')
    parser.add_argument('--wgpu',action='store_true',help='Use the existing WGPU driver for the CAD canvas. No driver installation.')
    parser.add_argument('--base',action='store_true',help='Run on the original commit, without the product patch.')
    parser.add_argument('--check-only',action='store_true',help='Only extract a new archive and verify all patches; never compile.')
    parser.add_argument('--make-manual-samples',action='store_true',help='Recreate two NEW drawings using the checked-in synthetic UI scenario, without customer or packaged DWGs.')
    parser.add_argument('--fixture-dir',type=Path,default=HERE/'fixtures',help='Optional local directory of the original hash-pinned synthetic DWGs; only required for all cases.')
    opt=parser.parse_args();repo=opt.repo.resolve()
    if opt.make_manual_samples and (opt.base or opt.check_only):
        parser.error('--make-manual-samples cannot be combined with --base or --check-only')
    if not opt.check_only and not opt.make_manual_samples:
        for name,h in FILES.items():check(opt.fixture_dir/(name+'.dwg'),h)
    if subprocess.check_output(['git','-C',str(repo),'rev-parse',REV+'^{commit}'],text=True).strip()!=REV:
        raise SystemExit('Public baseline not found; no checkout has been changed.')
    if not opt.check_only and not all((repo.parent/d/'Cargo.toml').is_file() for d in ['iced','bevy']):
        raise SystemExit('Missing sibling iced or bevy. Use the project build layout; no download attempted.')
    out=Path(tempfile.mkdtemp(prefix='qa182-',dir=None if opt.check_only else repo.parent))
    print('New isolated output:',out,flush=True)
    archive=out/'baseline.zip'
    subprocess.run(['git','-C',str(repo),'archive','--format=zip','-o',str(archive),REV],check=True)
    with zipfile.ZipFile(archive) as z:
        for name in z.namelist():
            if not (out/name).resolve().is_relative_to(out) or name.startswith(('/','\\')) or '\\' in name:
                raise SystemExit('Unsafe archive path')
        z.extractall(out)
    env=dict(os.environ,ICED_TEST_BACKEND=('wgpu' if opt.wgpu else 'tiny-skia'),RUST_MIN_STACK='67108864',CARGO_BUILD_JOBS='1',CARGO_PROFILE_TEST_DEBUG='0',CARGO_INCREMENTAL='0',CARGO_TARGET_DIR=str(out/'target'))
    for unwanted in ['OCS_PID_SPPID_RUNNER','GIT_DIR','GIT_WORK_TREE','GIT_INDEX_FILE']:
        env.pop(unwanted,None)
    for key in tuple(env):
        if key.startswith('OCS_PID_') or key.startswith('QA182_'):env.pop(key,None)
    # Only touch the new archive, never a connected checkout. Guard against parent-repo discovery.
    env['GIT_CEILING_DIRECTORIES']=str(out.parent)
    if not opt.base:
        patch=HERE/'qa182-candidate.patch'
        subprocess.run(['git','apply','--check',str(patch)],cwd=out,env=env,check=True)
        subprocess.run(['git','apply',str(patch)],cwd=out,env=env,check=True)
    d=out/'src/app/pid_shell'
    shutil.copyfile(HERE/'qa182.rs',d/'qa182.rs')
    with (d/'pid_editor_screen.rs').open('a',encoding='utf-8') as f:f.write('\ninclude!("qa182.rs");\n')
    if not opt.base:
        shutil.copyfile(HERE/'guard.rs',d/'qa182_guard.rs')
        with (d/'pid_editor_screen.rs').open('a',encoding='utf-8') as f:f.write('\ninclude!("qa182_guard.rs");\n')
    if opt.check_only:
        print('Archive and patch checked only. No drawing files checked and no tests run.');return
    if opt.make_manual_samples:
        temp=out/'synthetic-output';temp.mkdir()
        for k in ('TEMP','TMP','TMPDIR'):env[k]=str(temp)
        for k in ('XDG_CONFIG_HOME','XDG_DATA_HOME','XDG_CACHE_HOME','APPDATA','LOCALAPPDATA'):
            d=temp/k;d.mkdir();env[k]=str(d)
        subprocess.run(['cargo','--config','profile.test.package.OpenCADStudio.codegen-units=768','test','--offline','--locked','--lib','-j1','qa182_pair_edit_save_reopen_by_button','--','--test-threads=1'],cwd=out,env=env,check=True)
        matches=[p.parent for p in temp.glob('qa182-*-manual/V-8101.dxf') if (p.parent/'V-8202.dwg').is_file()]
        if len(matches)!=1:raise SystemExit('Synthetic output missing or ambiguous.')
        print('New locally generated, non-project drawings:',matches[0]);return
    if not opt.seed:raise SystemExit('Supply --seed from local pid-parse test files; do not use a project drawing.')
    seed=opt.seed.resolve();check(seed,SEED_SHA)
    for key,folder in [('QA182_SHOTS','frames'),('QA182_FIXTURES','test-pid'),('TMPDIR','tmp'),('XDG_CONFIG_HOME','prefs'),('XDG_DATA_HOME','data'),('XDG_CACHE_HOME','cache'),('APPDATA','roaming'),('LOCALAPPDATA','local')]:
        p=out/'qt182'/folder;p.mkdir(parents=True,exist_ok=True);env[key]=str(p)
    env['TEMP']=env['TMP']=env['TMPDIR']
    env['OCS_PID_SHELL_SNAPSHOT_DIR']=env['OCS_PID_SHELL_PICTURES']=env['QA182_SHOTS']
    cargo=['cargo','--config','profile.test.package.OpenCADStudio.codegen-units=768']
    subprocess.run([*cargo,'build','--offline','--locked','--example','pid_convert','-j1'],cwd=out,env=env,check=True)
    exe=out/'target/debug/examples'/('pid_convert.exe' if os.name=='nt' else 'pid_convert')
    target=Path(env['QA182_FIXTURES'])
    for case in FILES:
        src=target/(case+'.dwg');shutil.copyfile(opt.fixture_dir/src.name,src)
        subprocess.run([str(exe),str(src),'--out',str(target),'--plant','QA01','--seed-pid',str(seed)],cwd=out,env=env,check=True)
        for suffix in ['.pid','_Data.xml']:
            if not (target/(case+suffix)).is_file():raise SystemExit('Fixture conversion incomplete: '+case)
    tests=[*cargo,'test','--offline','--locked','--lib','-j1','qa182_','--','--test-threads=1','--nocapture']
    log=out/'qt182/tests.log'
    with log.open('w',encoding='utf-8') as f:r=subprocess.run(tests,cwd=out,env=env,stdout=f,stderr=subprocess.STDOUT)
    text=log.read_text(encoding='utf-8',errors='replace')
    print(text[-2500:]);print('Result log:',log)
    expected=sum(len(re.findall(r'(?m)^fn qa182_\w+\(\)\s*\{',p.read_text(encoding='utf8'))) for p in d.glob('qa182*.rs'))
    result=re.search(r'test result: ok\. (\d+) passed; 0 failed; 0 ignored;',text)
    if r.returncode or not result or int(result.group(1))!=expected or expected!=(11 if opt.base else 14):
        raise SystemExit('No pass: failed, empty or incomplete selection. Expected '+str(expected))
    print('Passed',expected,'offscreen cases only, not Windows or customer acceptance.')
if __name__=='__main__':main()
