#!/usr/bin/env python3
"""Small stdio MCP Apps bridge to io's existing native scene workbench."""
import argparse
import base64
import json
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
URI = 'ui://io-editor/app.html'
MIME = 'text/html;profile=mcp-app'

class Editor:
    def __init__(self, scene, port):
        self.scene = Path(scene).resolve()
        self.port = port
        self.frame = Path(tempfile.mkdtemp(prefix='io-mcp-editor-')) / 'frame.ppm'
        self.started = False
        self.preview_revision = None
        self.preview_error = None
        self.scene_stamp = None

    def stamp(self):
        info = self.scene.stat()
        return (info.st_mtime_ns, info.st_size)

    def request(self, request):
        with socket.create_connection(('127.0.0.1', self.port), timeout=5) as sock:
            sock.settimeout(45)
            sock.sendall(json.dumps(request, allow_nan=False).encode() + b'\n')
            with sock.makefile('rb') as stream:
                response = json.loads(stream.readline())
        if not response.get('ok'):
            raise ValueError(response.get('error', 'Editor command failed'))
        return response['result']

    def open(self):
        if self.started:
            return self.state()
        executable = ROOT / 'build' / 'io-editor'
        if not executable.is_file():
            raise ValueError('Build the editor first with make.')
        env = os.environ.copy()
        env['IO_WORKBENCH_FRAME'] = str(self.frame)
        run = subprocess.run([str(executable), '--port', str(self.port), 'open', str(self.scene),
                              '--engine', str(ROOT / 'build' / 'io')], cwd=ROOT, env=env,
                             text=True, capture_output=True, timeout=55)
        if run.returncode:
            raise ValueError(run.stderr.strip() or 'Could not open the editor')
        self.started = True
        self.scene_stamp = self.stamp()
        return self.state()

    def state(self):
        if not self.started:
            raise ValueError('Open the editor first.')
        return self.request({'op': 'state'})

    def refresh_preview(self, state):
        if state['revision'] != self.preview_revision:
            try:
                self.frame.unlink(missing_ok=True)
                self.request({'op': 'apply'})
                self.preview_revision = state['revision']
                self.preview_error = None
            except (OSError, ValueError) as exc:
                self.preview_error = str(exc)
        return self.preview_error

    def command(self, request):
        allowed = {'item.set', 'item.add', 'item.remove', 'asset.add', 'camera.set',
                   'lighting.set', 'light.upsert', 'light.remove', 'undo', 'redo', 'save'}
        if not isinstance(request, dict) or request.get('op') not in allowed:
            raise ValueError('Unsupported editor command.')
        result = self.request(request)
        state = self.state()
        if request['op'] == 'save':
            self.scene_stamp = self.stamp()
        error = self.refresh_preview(state)
        return {'result': result, 'state': state, 'preview_error': error}

    def view(self):
        state = self.state()
        try:
            stamp = self.stamp()
            if stamp != self.scene_stamp:
                if state['dirty']:
                    return {'state': state, 'image': None, 'preview_error':
                            'Scene changed on disk while the editor has unsaved changes. Resolve the conflict before reloading.'}
                self.request({'op': 'reload'})
                self.scene_stamp = stamp
                self.preview_revision = None
                state = self.state()
        except (OSError, ValueError) as exc:
            return {'state': state, 'image': None, 'preview_error': f'Cannot reload scene: {exc}'}
        error = self.refresh_preview(state)
        image = None
        if self.frame.exists():
            image = base64.b64encode(ppm_to_png(self.frame.read_bytes())).decode()
        return {'state': state, 'image': image, 'preview_error': error}


def ppm_to_png(ppm):
    # The engine writes an RGB P6 image with one fixed-format header.
    parts = ppm.split(b'\n', 3)
    if len(parts) != 4 or parts[0] != b'P6' or parts[2] != b'255':
        raise ValueError('Invalid preview frame')
    width, height = map(int, parts[1].split())
    if not (0 < width <= 8192 and 0 < height <= 8192 and len(parts[3]) == width * height * 3):
        raise ValueError('Invalid preview dimensions')
    step = max(1, (width + 799) // 800)
    out_width = (width + step - 1) // step
    out_height = (height + step - 1) // step
    pixels = parts[3]
    rows = bytearray()
    for y in range(0, height, step):
        rows.append(0)
        for x in range(0, width, step):
            i = (y * width + x) * 3
            rows.extend(pixels[i:i+3])
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', out_width, out_height, 8, 2, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(rows, 3)) + chunk(b'IEND', b''))


def text_result(value):
    return {'content': [{'type': 'text', 'text': json.dumps(value, separators=(',', ':'))}]}


def serve(editor):
    tools = [
        {'name': 'open_editor', 'description': 'Open a scene editor and live preview. The optional scene is a JSON path; omit it for the default scene.',
         'inputSchema': {'type': 'object', 'properties': {'scene': {'type': 'string'}}, 'additionalProperties': False},
         '_meta': {'ui': {'resourceUri': URI}}},
        {'name': 'editor_view', 'description': 'Get the current scene draft and latest renderer frame.',
         'inputSchema': {'type': 'object', 'properties': {}, 'additionalProperties': False},
         '_meta': {'ui': {'visibility': ['app', 'model']}}},
        {'name': 'editor_command', 'description': 'Edit the scene draft. Pass an existing workbench command as request; save explicitly.',
         'inputSchema': {'type': 'object', 'properties': {'request': {'type': 'object'}}, 'required': ['request'], 'additionalProperties': False},
         '_meta': {'ui': {'visibility': ['app', 'model']}}},
    ]
    for line in sys.stdin:
        try:
            msg = json.loads(line)
            method, params = msg.get('method'), msg.get('params', {})
            if 'id' not in msg:
                continue
            if method == 'initialize':
                result = {'protocolVersion': params.get('protocolVersion', '2025-06-18'),
                          'capabilities': {'tools': {}, 'resources': {}, 'extensions': {'io.modelcontextprotocol/ui': {}}},
                          'serverInfo': {'name': 'io-editor', 'version': '0.1.0'}}
            elif method == 'ping':
                result = {}
            elif method == 'tools/list':
                result = {'tools': tools}
            elif method == 'resources/list':
                result = {'resources': [{'uri': URI, 'name': 'io editor', 'mimeType': MIME, '_meta': {'ui': {}}}]}
            elif method == 'resources/read' and params.get('uri') == URI:
                result = {'contents': [{'uri': URI, 'mimeType': MIME, 'text': (Path(__file__).parent / 'app.html').read_text()}]}
            elif method == 'tools/call':
                try:
                    name = params.get('name')
                    if name == 'open_editor':
                        scene = params.get('arguments', {}).get('scene')
                        if scene:
                            path = Path(scene)
                            path = (ROOT / path).resolve() if not path.is_absolute() else path.resolve()
                            if editor.started and path != editor.scene:
                                raise ValueError('An editor is already open. Close its native window before opening another scene.')
                            editor.scene = path
                        state = editor.open()
                        editor.refresh_preview(state)
                        result = text_result({'state': state, 'preview_error': editor.preview_error})
                    elif name == 'editor_view':
                        result = text_result(editor.view())
                    elif name == 'editor_command':
                        result = text_result(editor.command(params.get('arguments', {}).get('request')))
                    else:
                        raise ValueError('Unknown tool')
                except (OSError, ValueError, subprocess.SubprocessError) as exc:
                    result = {'isError': True, 'content': [{'type': 'text', 'text': str(exc)}]}
            else:
                raise ValueError('Method not found')
            response = {'jsonrpc': '2.0', 'id': msg['id'], 'result': result}
        except Exception as exc:
            response = {'jsonrpc': '2.0', 'id': msg.get('id') if isinstance(locals().get('msg'), dict) else None,
                        'error': {'code': -32603, 'message': str(exc)}}
        print(json.dumps(response, separators=(',', ':')), flush=True)

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene', default=str(ROOT / 'assets/dungeon/entry.json'))
    parser.add_argument('--port', type=int, default=3764)
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error('port must be between 1 and 65535')
    serve(Editor(args.scene, args.port))
