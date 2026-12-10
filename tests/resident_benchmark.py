#!/usr/bin/env python3
"""Synthetic Xvfb resident benchmark. Run with target/release/screencraft."""
import json, os, statistics, time, unittest
from pathlib import Path
from shortcuts_test import Shortcuts, png_size
class Benchmark(Shortcuts):
    def test_benchmark(self):
        p=self.start()
        status=Path(f'/proc/{p.pid}/status')
        def memory():
            lines=dict(l.split(':',1) for l in status.read_text().splitlines() if ':' in l)
            return {k:int(lines[k].split()[0]) for k in ('VmRSS','VmHWM')}
        def ticks():
            a=Path(f'/proc/{p.pid}/stat').read_text().rsplit(')',1)[1].split()
            return int(a[11])+int(a[12])
        time.sleep(.2); initial=ticks(); t=time.monotonic(); time.sleep(5); elapsed=time.monotonic()-t
        cpu=100*(ticks()-initial)/os.sysconf('SC_CLK_TCK')/elapsed
        idle=memory(); samples=[]
        for _ in range(10):
            before=self.files(); t=time.perf_counter(); self.key('F9')
            while not (new:=self.files()-before):
                if time.perf_counter()-t>5: self.fail('capture timeout')
                time.sleep(.001)
            samples.append((time.perf_counter()-t)*1000)
            self.assertEqual(len(new),1); self.assertEqual(png_size(next(iter(new))),(80,60)); time.sleep(.1)
        print(json.dumps({'backend':'isolated Xvfb 640x480; crop 80x60; sound off','idle_seconds':elapsed,'idle_cpu_pct_of_one_core':cpu,'idle_rss_kib':idle['VmRSS'],'idle_peak_rss_kib':idle['VmHWM'],'resident_rss_after_ten_captures_kib':memory()['VmRSS'],'key_to_file_ms_samples':samples,'key_to_file_ms_median':statistics.median(samples),'key_to_file_ms_max':max(samples)},indent=2),flush=True)
if __name__=='__main__':
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(unittest.TestSuite([Benchmark('test_benchmark')])).wasSuccessful())
