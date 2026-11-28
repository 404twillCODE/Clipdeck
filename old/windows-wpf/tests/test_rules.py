"""User workflow regressions; every video and setting lives in a temporary directory."""
from pathlib import Path
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

INSTALL = Path(os.environ.get('OBS_SORTER_ROOT', Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(INSTALL/'engine'))
from sorter import Sorter, validate, rules_for


class CustomRulesTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.source = self.root/'incoming'
        self.source.mkdir()
        self.config = {'source_folder': str(self.source), 'rules': [
            {'name': 'Social', 'keywords': 'short, vertical', 'destination': str(self.root/'social'), 'enabled': True},
            {'name': 'Highlights', 'keywords': 'highlight', 'destination': str(self.root/'highlights'), 'enabled': True},
            {'name': 'Full sessions', 'keywords': '', 'destination': str(self.root/'sessions'), 'enabled': True}],
            'extensions': 'mp4, mkv, mov', 'date_folders': True, 'keep_names': False, 'copy_files': False,
            'auto_delete': False, 'auto_delete_folders': False, 'delete_length_minutes': 7, 'delete_length_days': 14,
            'vault_destination_folder': '', 'vault_categories': 'Favorites, YouTube'}
        self.events = []
        self.engine = Sorter(self.config, self.root/'settings.json', self.events.append)

    def tearDown(self):
        self.temp.cleanup()

    def file(self, name, age=60):
        path = self.source/name
        path.write_bytes(b'video sample')
        os.utime(path, (time.time()-age, time.time()-age))
        return path

    def test_preview_is_read_only_and_first_matching_rule_wins(self):
        self.file('VERTICAL highlight.MKV')
        before = sorted(str(p) for p in self.root.rglob('*'))
        rows = self.engine.preview()
        self.assertEqual(rows[0]['category'], 'Social')
        self.assertEqual(rows[0]['action'], 'Move')
        self.assertEqual(before, sorted(str(p) for p in self.root.rglob('*')))
        self.assertTrue(rows[0]['destination'].endswith('001.mkv'))

    def test_custom_routes_formats_and_fallback(self):
        paths = [self.file(n) for n in ('my short.mov', 'highlight.mkv', 'long session.mp4')]
        self.file('notes.txt')
        rows = self.engine.plan()
        self.assertEqual(self.engine.run_sorter(), 3)
        for row, path in zip(rows, sorted(paths, key=lambda p: p.name.lower())):
            self.assertFalse(path.exists())
            self.assertEqual(Path(row['destination']).read_bytes(), b'video sample')
        self.assertTrue((self.source/'notes.txt').exists())

    def test_preserve_names_copy_mode_and_collision_suffix(self):
        self.config.update(copy_files=True, keep_names=True, date_folders=False)
        source = self.file('highlight.mp4')
        dest = self.root/'highlights'
        dest.mkdir()
        (dest/source.name).write_bytes(b'original destination')
        self.engine.run_sorter()
        self.assertEqual((dest/source.name).read_bytes(), b'original destination')
        self.assertEqual((dest/'highlight (2).mp4').read_bytes(), b'video sample')
        self.assertTrue(source.exists())

    def test_sequential_names_use_highest_number_and_keep_extension(self):
        self.config['date_folders'] = False
        dest = self.root/'highlights'
        dest.mkdir()
        (dest/'009.mp4').write_bytes(b'existing')
        self.file('highlight.mkv')
        self.engine.run_sorter()
        self.assertTrue((dest/'010.mkv').exists())

    def test_unmatched_disabled_and_recent_files_stay_in_source(self):
        self.config['rules'] = self.config['rules'][:2]
        self.config['rules'][0]['enabled'] = False
        for name, age in [('short.mp4', 60), ('unmatched.mp4', 60), ('highlight.mp4', 0)]:
            self.file(name, age)
        rows = self.engine.plan()
        self.assertTrue(all(r['action'] == 'Skip' for r in rows))
        self.assertEqual(self.engine.run_sorter(), 0)
        self.assertEqual(len(list(self.source.iterdir())), 3)

    def test_overlapping_source_and_destination_are_rejected(self):
        for dest in (self.source, self.source/'nested', self.root):
            self.config['rules'][0]['destination'] = str(dest)
            with self.assertRaisesRegex(ValueError, 'separate'):
                self.engine.plan()

    def test_fallback_priority_and_path_traversal_are_rejected(self):
        self.config['rules'].reverse()
        with self.assertRaisesRegex(ValueError, 'bottom'):
            validate(self.config)
        self.config['rules'].reverse()
        self.config['vault_categories'] = '../escape'
        with self.assertRaisesRegex(ValueError, 'folder names'):
            validate(self.config)

    def test_destination_race_never_overwrites_existing_video(self):
        self.file('highlight.mp4')
        rows = self.engine.plan()
        target = Path(rows[0]['destination'])
        target.parent.mkdir(parents=True)
        target.write_bytes(b'created after preview')
        with patch.object(self.engine, 'plan', return_value=rows):
            self.assertEqual(self.engine.run_sorter(), 0)
        self.assertEqual(target.read_bytes(), b'created after preview')
        self.assertTrue((self.source/'highlight.mp4').exists())

    @unittest.skipUnless(os.name == 'nt', 'Windows recording locks')
    def test_writer_open_in_obs_is_not_moved_or_deleted(self):
        path = self.file('highlight.mp4')
        with path.open('ab'):
            self.assertEqual(self.engine.run_sorter(), 0)
        self.assertTrue(path.exists())

    def test_vault_uses_custom_categories_without_overwriting(self):
        self.config.update(vault_destination_folder=str(self.root/'favorites'), date_folders=False)
        self.file('highlight.mp4')
        self.engine.run_sorter()
        folder = self.root/'highlights'/'The Vault'/'YouTube'
        self.assertTrue(folder.is_dir())
        favorite = folder/'best.mkv'
        favorite.write_bytes(b'favorite')
        self.engine.sync_vault()
        target = self.root/'favorites'/'YouTube'/'best.mkv'
        self.assertEqual(target.read_bytes(), b'favorite')
        favorite.write_bytes(b'changed')
        self.engine.sync_vault()
        self.assertEqual(target.read_bytes(), b'favorite')

    def test_unknown_duration_keeps_original_and_short_cleanup_keeps_keyword_clips(self):
        self.config['auto_delete'] = True
        self.file('long session.mp4')
        self.file('highlight.mp4')
        with patch.object(self.engine, 'duration', return_value=None):
            self.assertEqual(self.engine.run_sorter(), 1)
        self.assertTrue((self.source/'long session.mp4').exists())
        with patch.object(self.engine, 'duration', return_value=60):
            self.assertEqual(self.engine.plan()[0]['action'], 'Delete')

    def test_old_cleanup_only_removes_eligible_date_folders(self):
        self.config['auto_delete_folders'] = True
        root = self.root/'sessions'
        for name in ('2020-01-01', time.strftime('%Y-%m-%d'), 'Favorites'):
            (root/name).mkdir(parents=True)
            (root/name/'keep.mp4').write_bytes(b'test')
        self.engine.cleanup_old_folders()
        self.assertFalse((root/'2020-01-01').exists())
        self.assertTrue((root/'Favorites'/'keep.mp4').exists())
        self.assertTrue((root/time.strftime('%Y-%m-%d')/'keep.mp4').exists())

    def test_legacy_folder_settings_are_preserved_and_backed_up(self):
        old = {'source_folder': str(self.source), 'backtrack_folder': str(self.root/'vertical'), 'replay_folder': str(self.root/'horizontal'), 'recording_folder': str(self.root/'recordings')}
        self.assertEqual(rules_for(old)[1]['destination'], old['replay_folder'])
        path = self.root/'settings.json'
        path.write_text(json.dumps(old))
        self.engine.save_configurations()
        self.assertEqual(json.loads(path.with_suffix('.pre-rules.json').read_text()), old)

    def test_backend_preview_sort_and_shutdown(self):
        self.file('highlight.mp4')
        data = self.root/'OBS File Sorter'
        data.mkdir()
        (data/'settings.json').write_text(json.dumps(self.config))
        process = subprocess.Popen([sys.executable, str(INSTALL/'engine'/'backend.py'), '--test'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding='utf-8', env=dict(os.environ, APPDATA=str(self.root)))
        try:
            # A bounded reader thread prevents a broken backend from hanging the suite.
            import queue
            import threading
            messages = queue.Queue()
            def read():
                for line in process.stdout:
                    messages.put(json.loads(line))
            threading.Thread(target=read, daemon=True).start()
            def until(kind):
                deadline = time.monotonic()+15
                while time.monotonic()<deadline:
                    event = messages.get(timeout=15)
                    if event['type'] == kind:
                        return event
                self.fail('Backend did not send '+kind)
            until('ready')
            process.stdin.write(json.dumps({'action': 'preview', 'settings': self.config})+'\n');process.stdin.flush()
            self.assertEqual(until('plan')['rows'][0]['category'], 'Highlights')
            self.assertTrue((self.source/'highlight.mp4').exists())
            process.stdin.write(json.dumps({'action': 'sort', 'settings': self.config})+'\n');process.stdin.flush()
            until('status')
            self.assertFalse((self.source/'highlight.mp4').exists())
            process.stdin.write('{"action":"shutdown"}\n');process.stdin.flush()
            process.wait(timeout=15)
            self.assertEqual(process.returncode, 0, process.stderr.read())
        finally:
            if process.poll() is None:
                process.kill();process.wait()
            process.stdin.close();process.stdout.close();process.stderr.close()


if __name__ == '__main__':
    unittest.main(verbosity=2)
