#!/usr/bin/env python3
"""Windows 版 tsh の通し試験。この機体の中・別のフォルダだけで、待つ側とつなぐ側の両方を動かす。 python test/win_loop_test.py tsh.exe"""
import hashlib,os,socket,subprocess,sys,tempfile,time
from pathlib import Path
B=str(Path(sys.argv[1]).resolve());T=Path(tempfile.mkdtemp(prefix='tsh-'));ng=0;sys.stdout.reconfigure(encoding='utf8')
def ok(n,c,x=''):
    global ng;print('合格' if c else 'だめ',n,'' if c else x,flush=True);ng+=not c
s=socket.create_server(('127.0.0.1',0));A=f'127.0.0.1:{s.getsockname()[1]}';s.close()
S={**os.environ,'TSH_DIR':str(T/'s'),'USERPROFILE':str(T)};C={**S,'TSH_DIR':str(T/'c')}
def run(*a,inp=b'',env=C,t=60): return subprocess.run([B,*map(str,a)],input=inp,capture_output=True,env=env,timeout=t)
srv=subprocess.Popen([B,'--serve',A],env=S)
try:
    time.sleep(1);k=run('--key').stdout.decode().strip();sk=run('--serve-key',env=S).stdout.decode().strip();ok('鍵が出る',k.startswith('tsh1') and sk.startswith('tsh1'),(k,sk))
    r=run('--add','me',A,sk);ok('相手の鍵を覚える',r.returncode==0,r.stderr.decode())
    r=run('me','--','echo no');ok('許していない相手は断る',r.returncode!=0 and not r.stdout,r.stdout)
    r=run('--allow','test',k,env=S);ok('鍵を許す',r.returncode==0,r.stderr.decode())
    r=run('me','--','"日本語 \'引用\'"; exit 7');ok('日本語と終わりの番号',r.stdout.decode('utf8','replace').strip()=="日本語 '引用'" and r.returncode==7,(r.returncode,r.stdout,r.stderr))
    f=T/'大きな物.bin';f.write_bytes(os.urandom(20<<20));h=lambda p:hashlib.sha256(p.read_bytes()).digest()
    r=run('cp',f,'me:back.bin');ok('20MB を送る',r.returncode==0 and h(T/'back.bin')==h(f),r.stderr.decode('utf8','replace'))
    n=0
    for i in range(20):
        g=T/f'g{i}.bin';r=run('cp','me:back.bin',g);good=r.returncode==0 and g.exists() and h(g)==h(f);n+=good
        if not good: print('  ',i,r.returncode,r.stderr.decode('utf8','replace').strip(),[(p.name,p.stat().st_size) for p in T.glob(f'g{i}*')],flush=True)
    ok('20MB をもらう（20回とも）',n==20,n)
    r=run('--remove','test',env=S);r=run('me','--','echo no');ok('取り消すと断る',r.returncode!=0 and not r.stdout,r.stdout)
finally: srv.kill()
print('全部合格' if not ng else f'だめ {ng} 件');sys.exit(bool(ng))
