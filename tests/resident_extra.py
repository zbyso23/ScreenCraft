#!/usr/bin/env python3
"""Additional GREEN lifecycle tests. Reuse unchanged RED fixture/test base."""
import os, signal, subprocess, time, unittest
from shortcuts_test import Shortcuts

class Lifecycle(Shortcuts):
    def test_16_shutdown_during_crop(self):
        p=self.start(); before=self.x.children()
        self.key('F11'); self.until(lambda:self.x.children()!=before,'overlay absent')
        p.send_signal(signal.SIGTERM); p.communicate(timeout=5)
        self.assertEqual(p.returncode,0)
        self.until(lambda:self.x.children()==before,'orphan overlay')
        self.assertFalse(self.grab_busy('F9')); self.assertFalse(self.files())
        self.assertIn('crop=10,20,80,60',self.cfg.read_text())
        self.start(); self.capture('F9',(80,60))

    def test_17_crash_cleanup(self):
        p=self.start(); before=self.x.children()
        self.key('F11'); self.until(lambda:self.x.children()!=before,'overlay absent')
        p.kill(); p.communicate(timeout=5)
        self.until(lambda:self.x.children()==before,'orphan overlay after SIGKILL')
        self.until(lambda:not self.grab_busy('F9'),'orphan hotkey')
        self.start(); self.capture('F9',(80,60))

    def test_18_crop_config_section_preservation(self):
        self.write_config('[shortcuts]\ncapture=Ctrl+Shift+F8\nfull=Ctrl+Shift+F7\n')
        original=self.cfg.read_text(); self.start(); before=self.x.children()
        self.key('F11'); self.until(lambda:self.x.children()!=before,'overlay absent')
        self.x.drag(100,100,199,179); self.x.key('ret')
        self.until(lambda:'crop=100,100,100,80' in self.cfg.read_text(),'crop not saved')
        self.assertEqual(self.cfg.read_text(),original.replace('crop=10,20,80,60','crop=100,100,100,80'))
        self.capture('F8',(100,80))
        self.assertEqual(self.cli('--clear-crop').returncode,0)
        self.capture('F8',(640,480))
        self.assertEqual(self.cli('--set-dir',str(self.shots)).returncode,0)
        self.assertIn('[shortcuts]\ncapture=Ctrl+Shift+F8\nfull=Ctrl+Shift+F7\n',self.cfg.read_text())

    def test_19_stop_no_unrelated_process(self):
        with subprocess.Popen(['sleep','30']) as unrelated:
            try:
                self.assertNotEqual(self.cli('--stop').returncode,0)
                self.assertIsNone(unrelated.poll())
                p=self.start(); self.assertEqual(self.cli('--stop').returncode,0)
                p.communicate(timeout=5); self.assertEqual(p.returncode,0)
                self.assertIsNone(unrelated.poll())
            finally: unrelated.terminate()

    def test_20_daemon_collision(self):
        self.assertTrue(self.grab('F10'))
        p=self.cli('--daemon'); self.assertNotEqual(p.returncode,0)
        self.assertIn(b'collision',p.stderr)
        self.assertFalse(self.grab_busy('F9'))
        self.ungrab('F10'); self.start()

if __name__=='__main__':
    # Only the new methods; original RED test suite is run separately.
    suite=unittest.TestSuite(Lifecycle(n) for n in unittest.defaultTestLoader.getTestCaseNames(Lifecycle) if int(n.split('_')[1])>=16)
    raise SystemExit(not unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful())
