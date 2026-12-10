#!/usr/bin/env python3
import os, subprocess, tempfile
from pathlib import Path
root=Path(__file__).resolve().parents[1]
with tempfile.TemporaryDirectory(prefix='screencraft-install-') as td:
    home=Path(td); env=os.environ.copy(); env['HOME']=str(home)
    config=home/'.config/screencraft/config.ini'; config.parent.mkdir(parents=True); config.write_text('sound=false\n')
    p=home/'.local/bin/screencraft'
    subprocess.run([str(root/'install.sh')],env=env,check=True)
    assert p.is_file() and os.access(p,os.X_OK)
    assert subprocess.check_output([str(p),'--version'],env=env).strip()==b'screencraft 0.4.0'
    m=home/'.local/bin/screencraft-mcp'
    assert subprocess.check_output([str(m),'--version'],env=env).strip()==b'screencraft-mcp 0.4.0'
    desk=home/'.local/share/applications/io.github.zbyso23.ScreenCraft.desktop'
    assert 'Exec='+str(p) in desk.read_text()
    subprocess.run([str(root/'uninstall.sh')],env=env,check=True)
    assert not desk.exists() and not p.exists() and not m.exists() and config.read_text()=='sound=false\n'
    subprocess.run([str(root/'uninstall.sh')],env=env,check=True)
print('PASS install/uninstall with isolated HOME, preserved config')
