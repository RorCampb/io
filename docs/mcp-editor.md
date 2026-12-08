# MCP scene editor

The MCP editor is a small view of the existing native scene workbench. It shows
frames from the engine, lets you move an item, undo, redo and save, and exposes
workbench commands to the assistant. It does not replace the camera-rig editor.

## Set up

Build the native programs:

```sh
make
```

Register the stdio server with Codex (use the absolute path for your checkout):

```sh
codex mcp add io-editor -- /usr/bin/python3 /absolute/path/to/io/tools/mcp-editor/server.py
```

Open a new chat so Codex discovers the server, then ask it to open the io editor
for a scene, for example `assets/dungeon/entry.json`. If no scene is supplied,
that dungeon scene is the default. Other MCP Apps hosts can run the same Python
command as a stdio MCP server and invoke `open_editor` with an optional `scene`
argument. Python's standard library is sufficient.

The editor and preview use native windows and need a graphical desktop. The
scene workbench listens on localhost port 3764 by default. Choose a different
port with `--port` in the server arguments if it is already occupied. Closing
the workbench asks about unsaved changes. If a chat ends while a workbench is
open, close that window before opening another session on the same port.

## How it works

The preview is a periodically refreshed image from the real renderer, not a
video stream. After an edit, the game preview process restarts with the draft;
this can take a moment and resets simulation state. The separate native window
can be used for camera controls. It may be visible behind the MCP view.

Changes made with the app or `editor_command` affect the shared workbench draft.
Save writes the scene after validation and checks for external changes. Saved
external scene-file edits are picked up automatically when the draft is clean.
If the draft has unsaved edits, the editor reports the conflict instead of
reloading. Changes to engine code require rebuilding and reopening the editor.

The workbench accepts `item.set`, `item.add`, `item.remove`, `asset.add`,
`camera.set`, `lighting.set`, `light.upsert`, `light.remove`, `undo`, `redo`, and
`save` commands. For example, the assistant can call `editor_command` with:

```json
{"request":{"op":"item.set","name":"landmark","values":{"position":[12,14,0]}}}
```

The scene format and validation remain those of the native workbench. Preview
snapshots are temporary files beside the scene so relative asset paths work.
