#!/usr/bin/env python3
"""Actual release CLI + Xvfb + independent PNG decoder (Python stdlib)."""
import binascii
import concurrent.futures
import datetime
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from x11_fixture import xvfb, env_for

BIN = Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/screencraft').resolve()
PASS = 0

def passed(name):
    global PASS
    PASS += 1
    print('PASS', name, flush=True)

def run(env, *args, success=True, **kwargs):
    p = subprocess.run([str(BIN), *map(str,args)], env=env, capture_output=True, timeout=10, **kwargs)
    assert (p.returncode == 0) == success, (args,p.returncode,p.stdout,p.stderr)
    return p

def path(p):
    return Path(os.fsdecode(p.stdout.rstrip(b'\n')))

def png(file):
    b = file.read_bytes(); assert b[:8] == b'\x89PNG\r\n\x1a\n'; offset=8; chunks=[]; header=None; ended=False
    while offset<len(b):
        n,=struct.unpack_from('>I',b,offset); name=b[offset+4:offset+8]; data=b[offset+8:offset+8+n]; crc,=struct.unpack_from('>I',b,offset+8+n)
        assert crc == binascii.crc32(name+data)&0xffffffff, name
        offset+=12+n
        if name==b'IHDR':
            header=struct.unpack('>IIBBBBB',data); assert header[2:]==(8,2,0,0,0)
        elif name==b'IDAT': chunks.append(data)
        elif name==b'IEND': ended=True; assert offset==len(b) and n==0
    assert ended and header and chunks
    w,h=header[:2]; raw=zlib.decompress(b''.join(chunks)); stride=w*3+1; assert len(raw)==h*stride
    rows=[]
    for y in range(h):
        r=bytearray(raw[y*stride+1:(y+1)*stride]); f=raw[y*stride]; assert f in (0,1)
        if f==1:
            for i in range(3,len(r)): r[i]=(r[i]+r[i-3])&255
        rows.append(r)
    return w,h,rows

def pixel(im,x,y): return tuple(im[2][y][x*3:x*3+3])

with tempfile.TemporaryDirectory(prefix='screencraft-integration-') as td:
    d=Path(td); cfg=d/'config'; home=d/'home'; home.mkdir(); dest=d/'new'/'shots'
    with xvfb(1600,800) as (display, desk):
        env=env_for(display,cfg); env['HOME']=str(home)
        assert b'0.3.1' in run(env,'--version').stdout; assert b'--cursor' in run(env,'--help').stdout
        run(env,'--unknown',success=False); run(env,'--dir',success=False); passed('CLI help/version and invalid arguments')
        desk.rect(0,0,1600,800,0x112233); desk.rect(0,0,800,800,0x00ff00); desk.rect(800,100,400,600,0x0000ff); desk.rect(1200,100,400,600,0x123456); desk.flush()
        p=path(run(env,'--silent','--dir',dest)); im=png(p); assert im[:2]==(1600,800); assert pixel(im,1,1)==(0,255,0); assert pixel(im,850,150)==(0,0,255); assert pixel(im,1250,150)==(18,52,86); passed('single-monitor PNG dimensions, CRC, DEFLATE, colors, nested directory')
        monitors=desk.set_primary(800,100,800,600); print('RandR virtual monitor fixture:',monitors)
        p=path(run(env,'--silent','--dir',dest)); im=png(p); assert im[:2]==(800,600); assert pixel(im,0,0)==(0,0,255); assert pixel(im,399,599)==(0,0,255); assert pixel(im,400,0)==(18,52,86); passed('real RandR API: primary monitor at nonzero X/Y, excludes other monitor')
        desk.red_cursor(801,101)
        a=png(path(run(env,'--silent','--no-cursor','--dir',dest))); b=png(path(run(env,'--silent','--cursor','--dir',dest)))
        for y in range(8):
            for x in range(8):
                assert pixel(a,x,y)==(0,0,255)
                assert pixel(b,x,y)==((255,0,0) if x<6 and y<6 else (0,0,255)), (x,y,pixel(b,x,y))
        passed('real XFixes cursor, exact hotspot and clipping against primary monitor')
        desk.red_cursor(100,100); c=png(path(run(env,'--silent','--cursor','--dir',dest))); assert c==a; passed('cursor entirely on another monitor excluded')
        (cfg/'screencraft').mkdir(parents=True); (cfg/'screencraft/config.ini').write_text('directory=~/from config\ncursor=true\nsound=false\n'); desk.red_cursor(801,101)
        p=path(run(env)); assert p.parent==home/'from config'; assert pixel(png(p),0,0)==(255,0,0)
        p=path(run(env,'--dir',dest,'--no-cursor')); assert p.parent==dest; assert pixel(png(p),0,0)==(0,0,255); passed('XDG config, tilde expansion, CLI precedence')
        e=env.copy(); e['TZ']='UTC0'; before=datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%d%H%M%S'); p=path(run(e,'--dir',d/'tz','--silent')); after=datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%d%H%M%S'); assert before<=p.stem.split('_')[-1]<=after; passed('timestamp uses process local timezone')
        orig={p:p.read_bytes() for p in dest.glob('*.png')}
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex: files=list(ex.map(lambda _:path(run(env,'--dir',dest,'--silent')),range(4)))
        assert len(set(files))==4 and not(set(files)&orig.keys()); assert all(p.read_bytes()==b for p,b in orig.items()); assert not list(dest.glob('*.tmp')); passed('parallel captures, no overwrite and no temporary files')
        bad=d/'not-dir'; bad.write_text('preserve'); run(env,'--dir',bad,success=False); assert bad.read_text()=='preserve'
        run(env,'--dir','/proc/screencraft-unwritable',success=False); passed('invalid and unwritable destination')
        if os.getuid()==0:
            # Run from an isolated readable path, with an intentionally protected directory.
            d.chmod(0o755); standalone=d/'test-bin'; shutil.copy2(BIN,standalone); standalone.chmod(0o755)
            noaccess=d/'noaccess'; noaccess.mkdir(mode=0o700)
            result=subprocess.run([str(standalone),'--dir',str(noaccess),'--silent'],env=env,capture_output=True,timeout=10,user=65534,group=65534,extra_groups=[])
            assert result.returncode!=0 and b"Permission denied" in result.stderr and not list(noaccess.iterdir()), result.stderr
        else:
            noaccess=d/'noaccess'; noaccess.mkdir(mode=0o500)
            try: run(env,'--dir',noaccess,'--silent',success=False); assert not list(noaccess.iterdir())
            finally: noaccess.chmod(0o700)
        passed('actual permission denial (non-root)')
        # Wayland goes to the screenshot portal, never to X11 (here: no session bus → clean failure).
        for value in ['wayland','Wayland']:
            e=env.copy(); e['XDG_SESSION_TYPE']=value; e['DBUS_SESSION_BUS_ADDRESS']='unix:path=/nonexistent'; p=run(e,'--dir',d/'wayland',success=False); assert b'D-Bus' in p.stderr, p.stderr
        e=env.copy(); e['WAYLAND_DISPLAY']='wayland-0'; e['DBUS_SESSION_BUS_ADDRESS']='unix:path=/nonexistent'; run(e,'--dir',d/'wayland',success=False); assert not (d/'wayland').exists(); passed('Wayland session never captures X11 even with valid DISPLAY')
        e=env.copy(); e['DISPLAY']='remote.example:0'; p=run(e,'--silent',success=False); assert b'remote' in p.stderr
        e['DISPLAY']=':65500'; p=run(e,'--silent',success=False); assert b'DISPLAY' in p.stderr; passed('remote display rejected and missing X server error')
        # Actual ALSA PCM path to a local null/file sink; no audio hardware needed.
        pcm=d/'chime.raw'; alsa=d/'alsa.conf'; alsa.write_text(f'pcm.null {{ type null }}\npcm.!default {{ type file slave.pcm "null" file "{pcm}" format "raw" }}\n')
        e=env.copy(); e['ALSA_CONFIG_PATH']=str(alsa); (cfg/'screencraft/config.ini').write_text('sound=true\n')
        p=run(e,'--dir',dest,'--silent'); assert not pcm.exists()
        run(e,'--dir',bad,success=False); assert not pcm.exists()
        (cfg/'screencraft/config.ini').write_text('sound=false\n'); run(e,'--dir',dest); assert not pcm.exists()
        (cfg/'screencraft/config.ini').write_text('sound=true\n')
        p=run(e,'--dir',dest); assert b'warning' not in p.stderr,p.stderr; assert pcm.exists() and pcm.stat().st_size>=5760, p.stderr
        samples=struct.unpack('<'+'h'*(pcm.stat().st_size//2),pcm.read_bytes()); assert max(samples)>1000 and min(samples)<-1000; passed('procedural FM audio through ALSA PCM; --silent/config disable; no audio on failed save')
        e['ALSA_CONFIG_PATH']=str(d/'nonexistent'); p=run(e,'--dir',dest); assert path(p).is_file() and b'warning' in p.stderr; passed('audio failure preserves screenshot and exit code 0')
        # Test child exits and does not spawn a daemon: all runs reaped; check same executable on /proc.
        for pid in Path('/proc').iterdir():
            if not pid.name.isdigit(): continue
            try: target=(pid/'exe').resolve(strict=True)
            except OSError: continue
            assert target!=BIN, f'lingering ScreenCraft process: {pid.name}'
        passed('one-shot process exits; no lingering ScreenCraft process')
    # 16-bit TrueColor, independent real XImage pixel layout.
    with xvfb(640,480,16) as (display,desk):
        desk.rect(0,0,320,480,0xf800); desk.rect(320,0,320,480,0x07e0); desk.flush()
        env=env_for(display,d/'fresh-config'); p=path(run(env,'--dir',dest,'--silent')); im=png(p); assert im[:2]==(640,480); assert pixel(im,10,10)==(255,0,0); assert pixel(im,400,10)==(0,255,0); passed('real X11 RGB565 (16-bit) conversion')
print(f'Integration: {PASS} groups PASS')
