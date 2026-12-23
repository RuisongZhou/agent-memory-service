#!/usr/bin/env python3
"""Kill the debuggable test variant with SIGKILL at the Nth call of a method: kill-at.py CLASS.METHOD N

Attaches jdb to the app on the device ANDROID_SERIAL names, asks you to start the work in the app, and kills the process
while it is held at that call, so before the method has done anything. Three steps of a restore:
  BackendService.counts 1       imported, not yet compared: the old memories stay
  BackendFiles.move 2           the old store is aside, the new one not in place: the old memories come back
  BackendFiles.keepReplaced 1   the new store has started: the new memories stay, the old ones are the snapshot
"""
import os
import subprocess
import sys
import threading
import time

ADB = ['adb', '-s', os.environ['ANDROID_SERIAL']]
PACKAGE = 'com.kylin100.agentmemory.test'
method, count = sys.argv[1], int(sys.argv[2])
pid = subprocess.check_output(ADB + ['shell', 'pidof', PACKAGE]).decode().strip()
port = subprocess.check_output(ADB + ['forward', 'tcp:0', 'jdwp:' + pid]).decode().strip()
jdb = subprocess.Popen(['jdb', '-attach', 'localhost:' + port], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                       stderr=subprocess.STDOUT, env={**os.environ, 'LANG': 'C', 'JAVA_TOOL_OPTIONS': '-Duser.language=en'})
seen, change = bytearray(), threading.Event()


def read():
    while True:
        data = os.read(jdb.stdout.fileno(), 4096)
        if not data:
            return
        seen.extend(data)
        change.set()


def wait(text, times, seconds):
    end = time.monotonic() + seconds
    while seen.count(text) < times:
        if time.monotonic() > end or jdb.poll() is not None:
            raise SystemExit('jdb did not get there: ' + seen.decode(errors='replace')[-600:])
        change.wait(0.05)
        change.clear()


def tell(line):
    jdb.stdin.write((line + '\n').encode())
    jdb.stdin.flush()


threading.Thread(target=read, daemon=True).start()
try:
    wait(b'Initializing jdb', 1, 20)
    tell('stop in com.kylin100.agentmemory.' + method)
    wait(b'Set breakpoint', 1, 20)
    print('Start the work in the app within 60 seconds.', flush=True)
    for number in range(1, count + 1):
        wait(b'Breakpoint hit', number, 60)
        if number < count:
            tell('cont')
    subprocess.run(ADB + ['shell', 'run-as', PACKAGE, 'kill', '-9', pid], check=True)
    print('killed', pid, 'at call', count, 'of', method)
finally:
    jdb.kill()
    subprocess.run(ADB + ['forward', '--remove', 'tcp:' + port], capture_output=True)
