#!/usr/bin/env python3
"""Use the memory service of the device ANDROID_SERIAL names, through adb forward. AM_PORT=18765 for the test variant.

  api.py health
  api.py content                       everything a person can see of the store, to compare before and after
  api.py purge PROJECT                 delete every memory of PROJECT, whatever its status

These call the configured models, which may cost money:
  api.py write PROJECT TEXT            add one memory and wait for it
  api.py search PROJECT QUERY
  api.py seed PROJECT                  add facts, instructions, sessions, entities and a correction
  api.py mcp QUERY PROJECT [PLATFORM]  initialize, tools/list and one search_memories over HTTP MCP
"""
import datetime
import http.client
import json
import os
import subprocess
import sys
import time

ADB = ['adb', '-s', os.environ['ANDROID_SERIAL']]
DEVICE_PORT = os.environ.get('AM_PORT', '8765')
PLATFORM = 'device-check'
STATUSES = ['current', 'superseded', 'conflict', 'candidate', 'stale']


def forward():
    return int(subprocess.check_output(ADB + ['forward', 'tcp:0', 'tcp:' + DEVICE_PORT]).strip())


PORT = forward()


def call(path, body=None, headers=None, timeout=180):
    conn = http.client.HTTPConnection('127.0.0.1', PORT, timeout=timeout)
    try:
        conn.request('POST' if body is not None else 'GET', path,
                     json.dumps(body).encode() if body is not None else None,
                     {'Host': '127.0.0.1:' + DEVICE_PORT, 'Content-Type': 'application/json',
                      'X-Memory-Platform': PLATFORM, **(headers or {})})
        reply = conn.getresponse()
        return reply.status, dict(reply.getheaders()), reply.read()
    finally:
        conn.close()


def api(path, body=None):
    status, _, data = call(path, body)
    if status != 200:
        raise RuntimeError(f'{path} HTTP {status}: {data[:300]!r}')
    return json.loads(data)


def write(project, text):
    now = datetime.datetime.now(datetime.timezone.utc).isoformat()
    return api('/v1/add_memories', {
        'scope': {'project': project, 'session': f's{time.time_ns()}'}, 'turnId': f'verify/{time.time_ns()}', 'sync': True,
        'messages': [{'role': 'user', 'content': text, 'timestamp': now},
                     {'role': 'assistant', 'content': '好的，记住了。', 'timestamp': now}]})


def search(project, query, top=5):
    return api('/v1/search_memories', {'scope': {'project': project}, 'query': query, 'topK': top})


def project_ids(project):
    found = api('/admin/list_memories', {'project': project, 'limit': 200, 'statuses': STATUSES})
    return [item['id'] for item in found['memories']]


def purge(project):
    removed = 0
    for memory_id in project_ids(project):
        status, _, _ = call('/v1/delete_memory', {'id': memory_id})
        removed += status == 200
    return removed, project_ids(project)


def rpc(method, params, number, version=None, platform=PLATFORM):
    headers = {'Accept': 'application/json, text/event-stream'}
    if version:
        headers['MCP-Protocol-Version'] = version
    body = {'jsonrpc': '2.0', 'method': method, 'params': params}
    if number is not None:
        body['id'] = number
    status, _, data = call('/mcp?platform=' + platform, body, headers)
    text = data.decode()
    if text.startswith(('event:', 'data:', 'id:')):
        text = next(line[5:] for line in text.splitlines() if line.startswith('data:') and '{' in line)
    return status, json.loads(text) if text.strip() else None


def mcp(query, project, platform=PLATFORM):
    print(f'endpoint http://127.0.0.1:{DEVICE_PORT}/mcp?platform=' + platform)
    status, reply = rpc('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {},
                                       'clientInfo': {'name': 'device-check', 'version': '1'}}, 1, None, platform)
    result = reply['result']
    version = result['protocolVersion']
    print('initialize HTTP', status, result['serverInfo'], version)
    status, _ = rpc('notifications/initialized', {}, None, version, platform)
    print('initialized HTTP', status)
    status, reply = rpc('tools/list', {}, 2, version, platform)
    print('tools/list HTTP', status, [tool['name'] for tool in reply['result']['tools']])
    status, reply = rpc('tools/call', {'name': 'search_memories', 'arguments': {
        'query': query, 'scope': {'project': project}}}, 3, version, platform)
    result = reply['result']
    found = json.loads(result['content'][0]['text']).get('results', [])
    print('search_memories HTTP', status, 'isError', result.get('isError', False), 'results', len(found),
          [item['memory']['text'] for item in found])


def seed(project):
    now = datetime.datetime.now(datetime.timezone.utc)
    turns = [
        ('s-1', [('user', '张伟负责测试平板的内核适配，每周三下午和我开例会。'), ('assistant', '记下了，周三下午和张伟开例会。')]),
        ('s-1', [('user', '测试机的资产编号是 TEST-0001，放在三楼实验室。'), ('assistant', '好的。')]),
        ('s-2', [('user', '李娜在北京负责采购，下周要订二十台显示器。'), ('assistant', '明白，二十台显示器由李娜采购。')]),
    ]
    for number, (session, messages) in enumerate(turns):
        at = (now + datetime.timedelta(seconds=number)).isoformat()
        done = api('/v1/add_memories', {
            'scope': {'project': project, 'session': session}, 'turnId': f'seed/{number}/{time.time_ns()}', 'sync': True,
            'messages': [{'role': role, 'content': content, 'timestamp': at} for role, content in messages]})
        print(session, done['status'], [memory['text'] for memory in done.get('memories', [])])
    for number, text in enumerate(['写给我的汇报先给结论，再给依据。', '代码注释一律用英文。']):
        done = api('/v1/add_memories', {'scope': {'project': project, 'session': 's-1'}, 'text': text,
                                        'memoryType': 'instruction', 'turnId': f'seed-i/{number}/{time.time_ns()}'})
        print('instruction', done['status'], done['memoryIds'])
    found = search(project, '测试机在哪里')['results'][0]['memory']['id']
    api('/v1/correct_memory', {'id': found, 'text': '测试机 TEST-0001 已搬到五楼机房。', 'reason': '搬迁'})
    print('corrected', found)


def pages(path, key, body):
    rows, cursor = [], None
    while True:
        reply = api(path, {**body, 'limit': 200, **({'cursor': cursor} if cursor else {})})
        rows += reply[key]
        cursor = reply.get('nextCursor')
        if not cursor:
            return rows


def content():
    memories = pages('/admin/list_memories', 'memories', {'statuses': STATUSES})
    entities = pages('/admin/list_entities', 'entities', {})
    requests = pages('/admin/list_requests', 'requests', {})
    turns = [api('/admin/request', {'requestId': row['id'].split(':')[-1]})['request'] for row in requests]
    return {
        'memories': sorted(([m['id'], m['type'], m['status'], m['text'], m['scope'], m.get('supersedes'),
                             m.get('supersededBy'), m['recordedAt']] for m in memories), key=str),
        'entities': sorted(([e['text'], e['entityType'], e['memoryCount']] for e in entities), key=str),
        'sessions': sorted({(t.get('project'), t.get('session')) for t in turns if t.get('kind') == 'mem0'}),
        'turns': sorted(([t['requestId'], t.get('session'), t['status'], t.get('inputMessages'), t['memoryIds']]
                         for t in turns), key=str),
    }


command, *rest = sys.argv[1:]
try:
    if command == 'health':
        print(json.dumps(api('/health'), ensure_ascii=False))
    elif command == 'write':
        print(json.dumps(write(*rest), ensure_ascii=False)[:600])
    elif command == 'search':
        print(json.dumps(search(*rest), ensure_ascii=False)[:1500])
    elif command == 'seed':
        seed(*rest)
    elif command == 'content':
        print(json.dumps(content(), ensure_ascii=False, indent=1))
    elif command == 'mcp':
        mcp(*rest)
    elif command == 'purge':
        print(purge(*rest))
    else:
        raise SystemExit(__doc__)
finally:
    subprocess.run(ADB + ['forward', '--remove', f'tcp:{PORT}'], capture_output=True)
