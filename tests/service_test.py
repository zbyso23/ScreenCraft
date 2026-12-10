#!/usr/bin/env python3
"""Isolated HOME, mock systemctl. No actual user service is started."""
import os, subprocess, tempfile
from pathlib import Path
root=Path(__file__).resolve().parents[1]
with tempfile.TemporaryDirectory(prefix='sc-service-') as td:
    home=Path(td); fake=home/'mock'; fake.mkdir()
    log=home/'systemctl.log'; sysctl=fake/'systemctl'
    sysctl.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$MOCK_LOG"\nexit "${MOCK_STATUS:-0}"\n'); sysctl.chmod(0o755)
    env=dict(os.environ, HOME=td, XDG_CONFIG_HOME=str(home/'cfg'), XDG_DATA_HOME=str(home/'data'), PATH=str(fake)+':'+os.environ['PATH'], MOCK_LOG=str(log))
    unit=home/'cfg/systemd/user/screencraft.service'; binary=home/'.local/bin/screencraft'
    def run(script,*args,ok=True,extra=None):
        p=subprocess.run([str(root/script),*args],env=dict(env,**(extra or {})),capture_output=True)
        assert (p.returncode==0)==ok,(p.returncode,p.stdout,p.stderr)
    run('install.sh'); assert not unit.exists() and not log.exists()
    run('install.sh','--service'); assert unit.read_bytes()==(root/'screencraft.service').read_bytes() and not log.exists()
    run('install.sh','--service'); assert not log.exists()
    run('uninstall.sh',ok=False,extra={'MOCK_STATUS':'1'}); assert unit.exists() and binary.exists()
    run('uninstall.sh'); assert not unit.exists() and not binary.exists()
    assert '--user disable --now screencraft.service' in log.read_text()
    unit.write_text('foreign service'); run('install.sh','--service',ok=False); assert unit.read_text()=='foreign service'
    run('uninstall.sh',ok=False); assert unit.read_text()=='foreign service'
print('PASS optional user service installation, failure-safe uninstall and foreign unit protection (mock systemctl)')
