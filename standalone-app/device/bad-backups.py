#!/usr/bin/env python3
"""Make files a restore must refuse, from a backup of the memories of `api.py seed`: bad-backups.py BACKUP.zip FOLDER

am-cut, am-bent, am-edited, am-version2, am-other are refused when the file is checked; am-counts and am-sql have
correct checksums and are refused after the import, before anything is replaced.
"""
import hashlib
import json
import pathlib
import sys
import zipfile

source, folder = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
folder.mkdir(parents=True, exist_ok=True)
data = source.read_bytes()
with zipfile.ZipFile(source) as good:
    manifest, dump = json.loads(good.read('manifest.json')), good.read('memory.surql')


def make(name, manifest, dump, checksums=True):
    if checksums:
        manifest = {**manifest, 'database': {'bytes': len(dump), 'sha256': hashlib.sha256(dump).hexdigest()}}
    text = json.dumps(manifest, ensure_ascii=False, indent=2).encode()
    with zipfile.ZipFile(folder / name, 'w', zipfile.ZIP_DEFLATED) as out:
        out.writestr('manifest.json', text)
        out.writestr('manifest.sha256', hashlib.sha256(text).hexdigest())
        out.writestr('memory.surql', dump)


(folder / 'am-cut.zip').write_bytes(data[:len(data) // 2])
bent = bytearray(data)
bent[len(bent) // 2] ^= 0x20
(folder / 'am-bent.zip').write_bytes(bent)
edited = dump.replace('三楼'.encode(), '四楼'.encode())
assert edited != dump
make('am-edited.zip', manifest, edited, checksums=False)
make('am-version2.zip', {**manifest, 'version': 2}, dump)
with zipfile.ZipFile(folder / 'am-other.zip', 'w') as out:
    out.writestr('notes.txt', 'nothing of ours')
counts = json.loads(json.dumps(manifest['counts']))
counts['tables']['memories'] += 1
make('am-counts.zip', {**manifest, 'counts': counts}, dump)
make('am-sql.zip', manifest, dump + b'\nINSERT INTO ((;\n')
