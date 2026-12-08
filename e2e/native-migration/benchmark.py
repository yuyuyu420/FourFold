import argparse, ctypes, hashlib, json, os, shutil, statistics, subprocess, threading, time
from pathlib import Path
from ctypes import wintypes

ROOT = Path(__file__).resolve().parents[2]
TASK = ROOT / 'e2e' / 'native-migration'
kernel = ctypes.WinDLL('kernel32', use_last_error=True)
psapi = ctypes.WinDLL('psapi', use_last_error=True)
user = ctypes.WinDLL('user32', use_last_error=True)

class Memory(ctypes.Structure):
    _fields_ = [('cb', wintypes.DWORD), ('PageFaultCount', wintypes.DWORD), ('PeakWorkingSetSize', ctypes.c_size_t), ('WorkingSetSize', ctypes.c_size_t), ('QuotaPeakPagedPoolUsage', ctypes.c_size_t), ('QuotaPagedPoolUsage', ctypes.c_size_t), ('QuotaPeakNonPagedPoolUsage', ctypes.c_size_t), ('QuotaNonPagedPoolUsage', ctypes.c_size_t), ('PagefileUsage', ctypes.c_size_t), ('PeakPagefileUsage', ctypes.c_size_t), ('PrivateUsage', ctypes.c_size_t)]
psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Memory), wintypes.DWORD]
psapi.GetProcessMemoryInfo.restype = wintypes.BOOL
kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel.OpenProcess.restype = wintypes.HANDLE
kernel.CloseHandle.argtypes = [wintypes.HANDLE]
class ProcessEntry(ctypes.Structure):
    _fields_ = [('dwSize', wintypes.DWORD), ('cntUsage', wintypes.DWORD), ('th32ProcessID', wintypes.DWORD), ('th32DefaultHeapID', ctypes.c_size_t), ('th32ModuleID', wintypes.DWORD), ('cntThreads', wintypes.DWORD), ('th32ParentProcessID', wintypes.DWORD), ('pcPriClassBase', wintypes.LONG), ('dwFlags', wintypes.DWORD), ('szExeFile', wintypes.WCHAR * 260)]
kernel.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD,wintypes.DWORD]
kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
kernel.Process32FirstW.argtypes=[wintypes.HANDLE,ctypes.POINTER(ProcessEntry)]
kernel.Process32NextW.argtypes=[wintypes.HANDLE,ctypes.POINTER(ProcessEntry)]
CALLBACK=ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
user.EnumWindows.argtypes=[CALLBACK,wintypes.LPARAM]
user.GetWindowThreadProcessId.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.DWORD)]
user.IsWindowVisible.argtypes=[wintypes.HWND]
user.GetWindowTextW.argtypes=[wintypes.HWND,wintypes.LPWSTR,ctypes.c_int]
user.PostMessageW.argtypes=[wintypes.HWND,wintypes.UINT,wintypes.WPARAM,wintypes.LPARAM]

def process_tree(pid):
    snap=kernel.CreateToolhelp32Snapshot(2,0)
    if snap==ctypes.c_void_p(-1).value: return [pid]
    rows=[]; entry=ProcessEntry();entry.dwSize=ctypes.sizeof(entry)
    try:
        more=kernel.Process32FirstW(snap,ctypes.byref(entry))
        while more:
            rows.append((entry.th32ProcessID,entry.th32ParentProcessID));more=kernel.Process32NextW(snap,ctypes.byref(entry))
    finally: kernel.CloseHandle(snap)
    family={pid}
    for _ in range(8):
        added={child for child,parent in rows if parent in family}-family
        if not added: break
        family.update(added)
    return family

def memory_tree(pid):
    working=private=0
    for child in process_tree(pid):
        handle=kernel.OpenProcess(0x410,False,child)
        if not handle: continue
        try:
            stats=Memory();stats.cb=ctypes.sizeof(stats)
            if psapi.GetProcessMemoryInfo(handle,ctypes.byref(stats),stats.cb): working+=stats.WorkingSetSize;private+=stats.PrivateUsage
        finally: kernel.CloseHandle(handle)
    return working,private

def measure(command,options,timeout=120):
    started=time.perf_counter();p=subprocess.Popen(command,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,cwd=ROOT)
    peaks=[0,0];stop=threading.Event();sampling_errors=[]
    def sample():
        try:
            while not stop.is_set():
                values=memory_tree(p.pid)
                for i,value in enumerate(values):peaks[i]=max(peaks[i],value)
                stop.wait(.01)
        except Exception as error:
            sampling_errors.append(repr(error))
    thread=threading.Thread(target=sample);thread.start()
    try:
        out,err=p.communicate(json.dumps(options,ensure_ascii=True).encode('ascii'),timeout=timeout)
        wall=(time.perf_counter()-started)*1000
    finally:
        if p.poll() is None:
            subprocess.run(['taskkill','/PID',str(p.pid),'/T','/F'],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,check=False)
            if p.poll() is None:p.kill()
            p.wait()
        stop.set();thread.join()
    if p.returncode:raise RuntimeError(f'{command[0]} exited {p.returncode}: {err.decode("utf-8",errors="replace")[-2500:]}')
    if sampling_errors:raise RuntimeError('Memory sampling failed: '+repr(sampling_errors))
    lines=out.decode('utf-8',errors='replace').splitlines()
    result=next((json.loads(line) for line in reversed(lines) if line.startswith('{')),None)
    if result is None:raise RuntimeError('No benchmark result: '+repr(lines[-3:]))
    if not all(peaks):raise RuntimeError('No process memory samples were collected')
    return dict(result,wall_ms=wall,peak_tree_working_bytes=peaks[0],peak_tree_private_bytes=peaks[1])

def window_for(pid):
    windows=[]
    @CALLBACK
    def visit(hwnd,_):
        owner=wintypes.DWORD();user.GetWindowThreadProcessId(hwnd,ctypes.byref(owner))
        if owner.value==pid and user.IsWindowVisible(hwnd):
            title=ctypes.create_unicode_buffer(512);user.GetWindowTextW(hwnd,title,len(title))
            if '一键解压' in title.value:windows.append(hwnd)
        return True
    user.EnumWindows(visit,0)
    return windows[0] if windows else None

def startup(executable,iterations,outdir):
    runs=[]
    for i in range(iterations):
        folder=outdir/(executable.parent.name+f'-startup-{i}');folder.mkdir(parents=True,exist_ok=True)
        isolated=folder/'FourLayerExtractor.exe';shutil.copy2(executable,isolated);(folder/'passwords.json').write_text('{}',encoding='utf-8')
        start=time.perf_counter();p=subprocess.Popen([str(isolated)],cwd=folder)
        handle=None
        try:
            while time.perf_counter()-start<15:
                handle=window_for(p.pid)
                if handle:break
                if p.poll() is not None:raise RuntimeError('GUI exited before a visible window')
                time.sleep(.005)
            if not handle:raise TimeoutError('No visible application window')
            ready_ms=(time.perf_counter()-start)*1000
            time.sleep(.7);working,private=memory_tree(p.pid)
            runs.append(dict(visible_window_ms=ready_ms,idle_tree_working_bytes=working,idle_tree_private_bytes=private))
            user.PostMessageW(handle,0x10,0,0);p.wait(timeout=10)
        finally:
            if p.poll() is None:p.kill();p.wait()
            shutil.rmtree(folder,ignore_errors=True)
    return runs

def sha(path):
    digest=hashlib.sha256()
    with open(path,'rb') as source:
        for block in iter(lambda:source.read(4*1024*1024),b''):digest.update(block)
    return digest.hexdigest()

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--rounds',type=int,default=5)
    parser.add_argument('--mode',choices=['all','crypto','startup'],default='all')
    parser.add_argument('--timeout',type=int,default=120)
    parser.add_argument('--output',type=Path)
    args=parser.parse_args()
    if args.rounds<1:parser.error('--rounds must be positive')
    directory=args.output or TASK/'results'/time.strftime('%Y%m%d-%H%M%S')
    directory.mkdir(parents=True,exist_ok=False)
    baseline=ROOT/'dist/csharp-baseline/FourLayerExtractor.exe';native=ROOT/'dist/native/FourLayerExtractor.exe'
    cached_dotnet=ROOT/'e2e/imdisk-separate/dotnet-sdk/dotnet.exe'
    installed_dotnet=Path(os.environ['DOTNET_ROOT'])/'dotnet.exe' if os.environ.get('DOTNET_ROOT') else None
    dotnet=cached_dotnet if cached_dotnet.is_file() else installed_dotnet if installed_dotnet and installed_dotnet.is_file() else shutil.which('dotnet')
    if dotnet is None:raise RuntimeError('Install .NET 8 SDK or set DOTNET_ROOT for the C# reference benchmark')
    managed=[str(dotnet),str(TASK/'bin/Release/net8.0-windows/win-x64/ManagedBench.dll')]
    rust=[str(ROOT/'dist/native/fourlayer-cli.exe')]
    report=dict(status='running',started_at=time.strftime('%Y-%m-%dT%H:%M:%S%z'),method=dict(rounds=args.rounds,run_order='alternating',memory='process tree working set/private bytes sampled every 10 ms; sampling may miss brief spikes',startup='time to first visible top-level window; idle memory after 700 ms; repeated warm-cache launches',core='same file/password/KDF/algorithms, 3 repeats within each process; discard first as warmup; median of remaining 2; no RAM disk',chain='fresh identical embedded PeaZip package for every run; prepare/extract/cleanup reported separately'),executables={})
    machine=TASK/'machine-info.json'
    if machine.is_file():report['machine']=json.loads(machine.read_text(encoding='utf-8-sig'))
    validation=TASK/'validation.json'
    if validation.is_file():report['validation']=json.loads(validation.read_text(encoding='utf-8'))
    for name,path in [('csharp',baseline),('rust',native),('managed_bench',Path(managed[1])),('native_cli',Path(rust[0]))]:
        report['executables'][name]=dict(path=str(path),bytes=path.stat().st_size,sha256=sha(path))
    def checkpoint():
        temporary=directory/'benchmark.tmp'
        temporary.write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8')
        temporary.replace(directory/'benchmark.json')
    checkpoint()
    print('Results:',directory,flush=True)
    try:
        if args.mode in ('all','crypto'):
            fixtures=json.loads((TASK/'fixtures/fixtures.json').read_text(encoding='utf-8'));report['crypto']={};report['fixtures']=[]
            for case in fixtures:
                source=TASK/'fixtures'/Path(case['input']).name
                report['fixtures'].append(dict(name=case['name'],input=str(source),encrypted_sha256=sha(source),plaintext_sha256=case['sha256'],payload_sha256=case['payload_sha256'],bytes=case['bytes'],version=case['version'],algorithm=case['algorithm'],kdf_config=0,chain=case['chain']))
                case['input']=str(source)
                if case['chain']:continue
                runs={'csharp':[],'rust':[]}
                report['crypto'][case['name']]=dict(bytes=case['bytes'],runs=runs)
                for round_number in range(args.rounds):
                    for name in (['csharp','rust'] if round_number%2==0 else ['rust','csharp']):
                        print(f'Crypto {case["name"]} round {round_number+1}/{args.rounds}: {name}',flush=True)
                        output=directory/f'{case["name"]}-{name}.zip';command=(managed if name=='csharp' else rust)+['decrypt',case['input'],str(output)]
                        result=measure(command,dict(password=case['password'],repeat=3),args.timeout)
                        actual=sha(output)
                        if actual!=case['sha256']:raise RuntimeError('Decrypted bytes differ: '+name+' '+case['name'])
                        result['output_sha256']=actual;result['hash_match']=True
                        result['warm_median_ms']=statistics.median(result['milliseconds'][1:]);runs[name].append(result);output.unlink();checkpoint()
            chain=next(case for case in fixtures if case['chain']);report['chain']={'csharp':[],'rust':[]}
            for round_number in range(args.rounds):
                for name in (['csharp','rust'] if round_number%2==0 else ['rust','csharp']):
                    print(f'Chain round {round_number+1}/{args.rounds}: {name}',flush=True)
                    output=directory/f'chain-{name}-{round_number}';temp=directory/f'temp-{name}-{round_number}';output.mkdir();temp.mkdir()
                    source=TASK/'fixtures'/Path(chain['input']).name
                    result=measure((managed if name=='csharp' else rust)+['extract',str(source),str(output),str(temp),'2'],dict(password=chain['password']),args.timeout)
                    final=list(output.rglob('最终内容.bin'))
                    if len(final)!=1 or sha(final[0])!=chain['payload_sha256']:raise RuntimeError('End-to-end output mismatch '+name)
                    if list(temp.iterdir()):raise RuntimeError('Temporary files remain after benchmark '+name)
                    result['hash_match']=True;result['output_sha256']=chain['payload_sha256'];result['temp_clean']=True
                    report['chain'][name].append(result);shutil.rmtree(output);shutil.rmtree(temp);checkpoint()
        if args.mode in ('all','startup'):
            report['startup']={'csharp':[],'rust':[]}
            for round_number in range(args.rounds):
                order=[('csharp',baseline),('rust',native)] if round_number%2==0 else [('rust',native),('csharp',baseline)]
                for name,path in order:
                    print(f'Startup round {round_number+1}/{args.rounds}: {name}',flush=True)
                    report['startup'][name].extend(startup(path,1,directory));checkpoint()
        report['status']='passed';report['completed_at']=time.strftime('%Y-%m-%dT%H:%M:%S%z');checkpoint()
    except BaseException as error:
        report['status']='failed';report['error']=repr(error);checkpoint();raise
    print(directory/'benchmark.json',flush=True)

if __name__=='__main__':main()
