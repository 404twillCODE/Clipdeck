"""Configurable, source-readable sorting engine. Preview never writes to disk."""
from pathlib import Path
from datetime import datetime
import copy
import json
import logging
import os
import re
import shutil
import subprocess
import threading
import time

VIDEO_TYPES = {'.mp4', '.mkv', '.mov', '.webm', '.m4v', '.avi', '.ts'}
LOG = logging.getLogger('obs-sorter')


def stable_reader(path):
    """On Windows, refuse a read while another handle has the file open for writing."""
    if os.name != 'nt':
        return path.open('rb')
    import ctypes
    import msvcrt
    from ctypes import wintypes
    create = ctypes.WinDLL('kernel32', use_last_error=True).CreateFileW
    create.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                       wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    create.restype = wintypes.HANDLE
    handle = create(str(path), 0x80000000, 1 | 4, None, 3, 0x80, None)
    if handle == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    return os.fdopen(msvcrt.open_osfhandle(handle, os.O_RDONLY | os.O_BINARY), 'rb')


def rules_for(config):
    if 'rules' in config:
        return copy.deepcopy(config['rules'])
    return [{'name': name, 'keywords': word, 'destination': config.get(key, ''), 'enabled': True}
            for name, word, key in [('Vertical clips', 'backtrack', 'backtrack_folder'),
                                    ('Horizontal clips', 'replay', 'replay_folder'),
                                    ('Recordings', '', 'recording_folder')]]


def within(path, parent):
    return path == parent or parent in path.parents


def validate(config):
    source = Path(config.get('source_folder', '')).expanduser()
    if not config.get('source_folder') or not source.is_absolute() or not source.is_dir():
        raise ValueError('Choose an existing source folder first.')
    source = source.resolve()
    rules = [r for r in rules_for(config) if r.get('enabled', True)]
    if not rules:
        raise ValueError('Enable at least one sorting rule.')
    for i, rule in enumerate(rules):
        if not str(rule.get('name', '')).strip():
            raise ValueError('Give every rule a category name.')
        dest = Path(rule.get('destination', ''))
        if not rule.get('destination') or not dest.is_absolute():
            raise ValueError('Choose a destination for ' + rule['name'] + '.')
        if within(source, dest.resolve()) or within(dest.resolve(), source):
            raise ValueError('Source and destination folders must be separate, without one inside the other.')
        if not str(rule.get('keywords', '')).strip() and i != len(rules)-1:
            raise ValueError('A rule with no keywords matches everything. Move it to the bottom.')
    extensions = {'.'+e.strip().lower().lstrip('.') for e in config.get('extensions', 'mp4').split(',') if e.strip()}
    if not extensions or not extensions <= VIDEO_TYPES:
        raise ValueError('Choose video formats from MP4, MKV, MOV, WEBM, M4V, AVI or TS.')
    for key, default in [('delete_length_minutes', 7), ('delete_length_days', 14)]:
        if int(config.get(key, default)) <= 0:
            raise ValueError('Cleanup thresholds must be positive whole numbers.')
    if config.get('vault_destination_folder'):
        vault = Path(config['vault_destination_folder'])
        if not vault.is_absolute() or within(vault.resolve(), source) or within(source, vault.resolve()):
            raise ValueError('Choose a Vault destination outside the source folder.')
        for rule in rules:
            dest = Path(rule['destination']).resolve()
            if within(vault.resolve(), dest) or within(dest, vault.resolve()):
                raise ValueError('Keep the Vault destination separate from sorting destinations.')
    categories = [c.strip() for c in config.get('vault_categories', 'Fortnite, R.E.P.O, Random').split(',') if c.strip()]
    if any(c in ('.', '..') or re.search(r'[<>:"/\\|?*\x00-\x1f]', c) or c.endswith(('.', ' ')) or re.match(r'^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)', c, re.I) for c in categories):
        raise ValueError('Vault category names must be valid folder names, without slashes.')
    return source, rules, extensions, categories


class Sorter:
    def __init__(self, config, settings_file, emit, stop_event=None, enqueue=None):
        self.config = config
        self.settings_file = Path(settings_file)
        self.emit = emit
        self.stop = stop_event or threading.Event()
        self.enqueue = enqueue or (lambda fn: fn())

    def save_configurations(self):
        self.settings_file.parent.mkdir(parents=True, exist_ok=True)
        if self.settings_file.exists() and not self.settings_file.with_suffix('.pre-rules.json').exists():
            shutil.copy2(self.settings_file, self.settings_file.with_suffix('.pre-rules.json'))
        temp = self.settings_file.with_suffix('.tmp')
        temp.write_text(json.dumps(self.config, indent=2), encoding='utf-8')
        os.replace(temp, self.settings_file)

    def duration(self, path):
        try:
            result = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'default=noprint_wrappers=1:nokey=1', str(path)], capture_output=True, text=True, timeout=15, creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
            return float(result.stdout) if result.returncode == 0 else None
        except (OSError, ValueError, subprocess.TimeoutExpired):
            return None

    def plan(self):
        source, rules, extensions, _ = validate(self.config)
        rows, reserved, counters = [], set(), {}
        now = time.time()
        for path in sorted(source.iterdir(), key=lambda p: p.name.lower()):
            if path.is_symlink() or not path.is_file() or path.suffix.lower() not in extensions:
                continue
            stat = path.stat()
            row = {'source': str(path), 'filename': path.name, 'category': '', 'destination': '', 'action': 'Skip', 'reason': '', '_size': stat.st_size, '_mtime': stat.st_mtime_ns}
            rule = next((r for r in rules if not str(r.get('keywords', '')).strip() or any(k.strip().casefold() in path.name.casefold() for k in str(r['keywords']).split(',') if k.strip())), None)
            if not rule:
                row['reason'] = 'No matching rule'
            elif now-stat.st_mtime < 10 or not stat.st_size:
                row['reason'] = 'Recent or empty file; try again when recording finishes'
            else:
                row['category'] = rule['name']
                folder = Path(rule['destination'])
                if self.config.get('date_folders', True):
                    folder /= datetime.fromtimestamp(stat.st_mtime).strftime('%Y-%m-%d')
                if self.config.get('keep_names', False):
                    target = folder/path.name
                    index = 2
                    while target.exists() or str(target).casefold() in reserved:
                        target = folder/(path.stem + f' ({index})' + path.suffix.lower())
                        index += 1
                else:
                    key = str(folder).casefold()
                    if key not in counters:
                        counters[key] = max((int(p.stem) for p in folder.iterdir() if p.is_file() and p.stem.isdigit()), default=0) if folder.exists() else 0
                    while True:
                        counters[key] += 1
                        target = folder/(f'{counters[key]:03d}'+path.suffix.lower())
                        if not target.exists() and str(target).casefold() not in reserved:
                            break
                row.update(destination=str(target), action='Copy' if self.config.get('copy_files', False) else 'Move')
                reserved.add(str(target).casefold())
                # Keep the existing short-recording option limited to the fallback rule.
                if self.config.get('auto_delete') and not rule.get('keywords', '').strip():
                    length = self.duration(path)
                    if length is None:
                        row.update(action='Skip', reason='Duration unavailable; install FFmpeg to use short-recording cleanup')
                    elif length <= int(self.config.get('delete_length_minutes', 7))*60:
                        row.update(action='Delete', reason='Short-recording cleanup threshold')
            rows.append(row)
        return rows

    def preview(self):
        rows = self.plan()
        self.emit({'type': 'plan', 'rows': [{k: v for k, v in r.items() if not k.startswith('_')} for r in rows]})
        return rows

    def run_sorter(self):
        rows = self.plan()
        _, _, _, categories = validate(self.config)
        completed = 0
        for row in rows:
            if self.stop.is_set():
                break
            if row['action'] == 'Skip':
                LOG.info('Skipped %s: %s', row['filename'], row['reason'])
                continue
            path = Path(row['source'])
            try:
                # Recheck stability before touching OBS output.
                stat = path.stat()
                if stat.st_size != row['_size'] or stat.st_mtime_ns != row['_mtime']:
                    LOG.info('Skipped changing file: %s', path.name)
                    continue
                if row['action'] == 'Delete':
                    with stable_reader(path):
                        path.unlink()
                else:
                    target = Path(row['destination'])
                    target.parent.mkdir(parents=True, exist_ok=True)
                    # Exclusive creation guarantees existing videos are never overwritten.
                    created = False
                    try:
                        with stable_reader(path) as src, target.open('xb') as dst:
                            created = True
                            shutil.copyfileobj(src, dst)
                            dst.flush()
                        shutil.copystat(path, target)
                        after = path.stat()
                        if after.st_size != row['_size'] or after.st_mtime_ns != row['_mtime']:
                            target.unlink()
                            LOG.warning('Recording still changing; kept original: %s', path.name)
                            continue
                        if row['action'] == 'Move':
                            path.unlink()
                    except FileExistsError:
                        LOG.warning('Destination appeared after preview; skipped %s', path.name)
                        continue
                    except Exception:
                        # Only remove the partial output we created, never another process's file.
                        if created and target.exists():
                            target.unlink()
                        raise
                    if self.config.get('vault_destination_folder'):
                        for name in categories:
                            (target.parent/'The Vault'/name).mkdir(parents=True, exist_ok=True)
                completed += 1
                LOG.info('%s: %s%s', row['action'], path.name, ' → '+row['destination'] if row['destination'] else '')
            except OSError as error:
                LOG.warning('Could not process %s: %s', path.name, error)
        self.sync_vault()
        self.emit({'type': 'status', 'message': f'Finished · {completed} files processed · {len(rows)-completed} skipped'})
        return completed

    def sync_vault(self):
        if not self.config.get('vault_destination_folder'):
            return
        _, rules, extensions, categories = validate(self.config)
        for root in {Path(r['destination']) for r in rules if Path(r['destination']).is_dir()}:
            folders = [p for p in root.iterdir() if p.is_dir() and re.fullmatch(r'\d{4}-\d{2}-\d{2}', p.name)] if self.config.get('date_folders', True) else [root]
            for folder in folders:
                for category in categories:
                    vault = folder/'The Vault'/category
                    if not vault.is_dir() or vault.is_symlink():
                        continue
                    for file in vault.iterdir():
                        if file.is_symlink() or not file.is_file() or file.suffix.lower() not in extensions:
                            continue
                        target = Path(self.config['vault_destination_folder'])/category/file.name
                        target.parent.mkdir(parents=True, exist_ok=True)
                        created = False
                        try:
                            with file.open('rb') as src, target.open('xb') as dst:
                                created = True
                                shutil.copyfileobj(src, dst)
                            LOG.info('Saved to Vault: %s', file.name)
                        except FileExistsError:
                            pass
                        except OSError:
                            if created and target.exists():
                                target.unlink()
                            raise

    def cleanup_old_folders(self):
        if not self.config.get('auto_delete_folders') or not self.config.get('date_folders', True):
            return
        _, rules, _, _ = validate(self.config)
        for root in {Path(r['destination']) for r in rules if Path(r['destination']).is_dir()}:
            for folder in root.iterdir():
                if folder.is_symlink() or not folder.is_dir():
                    continue
                try:
                    date = datetime.strptime(folder.name, '%Y-%m-%d')
                except ValueError:
                    continue
                if (datetime.now()-date).days > int(self.config.get('delete_length_days', 14)):
                    shutil.rmtree(folder)
                    LOG.info('Removed old date folder: %s', folder)

    def delayed_sort(self):
        self.emit({'type': 'delay', 'until': time.time()+5})
        def later():
            if not self.stop.wait(5):
                self.enqueue(self.run_sorter)
        threading.Thread(target=later, daemon=True).start()

    def listen_for_hotkeys(self):
        import keyboard
        for key in ('f9', 'f14'):
            keyboard.add_hotkey(key, self.delayed_sort)
        self.stop.wait()


def make_engine(config, settings_file, emit, stop_event=None, enqueue=None):
    return Sorter(config, settings_file, emit, stop_event, enqueue)
