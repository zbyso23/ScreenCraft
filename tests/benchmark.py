#!/usr/bin/env python3
"""Five independent CLI runs per resolution, actual Xvfb capture and PNG save."""
import json, os, re, statistics, subprocess, sys, tempfile, time
from pathlib import Path
from x11_fixture import xvfb, env_for

binary=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/screencraft').resolve()
results=[]
with tempfile.TemporaryDirectory(prefix='screencraft-bench-') as td:
    base=Path(td)
    for w,h in [(1366,768),(1920,1080),(2560,1440),(3840,2160)]:
        samples=[]
        with xvfb(w,h) as (display,desk):
            # Fixed multicolored pattern; not a claim about all desktop contents.
            for y in range(0,h,32):
                for x in range(0,w,32):
                    c=(((x*13+y*7)&255)<<16)|(((x*3+y*17)&255)<<8)|((x*11+y*5)&255)
                    desk.rect(x,y,min(32,w-x),min(32,h-y),c)
            desk.flush()
            env=env_for(display,base/'cfg');env['SCREENCRAFT_BENCH']='1'
            for i in range(5):
                rss=base/'rss'; before=time.perf_counter()
                p=subprocess.run(['/usr/bin/time','-f','%M','-o',str(rss),str(binary),'--silent','--dir',str(base/'out')],env=env,capture_output=True,timeout=20,check=True)
                elapsed=(time.perf_counter()-before)*1000
                values={k:float(v) for k,v in re.findall(r'(\w+_ms)=([\d.]+)',p.stderr.decode())};assert len(values)>=5,p.stderr
                path=Path(os.fsdecode(p.stdout.rstrip(b'\n')))
                values.update(process_wall_ms=round(elapsed,3),peak_rss_kib=int(rss.read_text().strip()),png_bytes=path.stat().st_size)
                samples.append(values);path.unlink()
        medians={k:round(statistics.median(s[k] for s in samples),3) for k in samples[0]}
        r={'width':w,'height':h,'median':medians,'samples':samples};results.append(r);print(w,h,medians,flush=True)
report={'binary_bytes':binary.stat().st_size,'profile':'Xvfb 24-bit TrueColor, 32x32 color blocks, --silent, 5 runs','results':results}
if len(sys.argv)>2:Path(sys.argv[2]).write_text(json.dumps(report,indent=2)+'\n')
