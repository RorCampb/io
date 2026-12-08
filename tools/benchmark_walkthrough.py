#!/usr/bin/env python3
"""Run a paced, AI-driven hillside walkthrough and summarize native measurements.

The generated scene is a saved benchmark input; the authored scene is untouched.
"""
import argparse
import copy
import datetime as dt
import hashlib
import json
import math
from pathlib import Path
import platform
import statistics
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SCENE = ROOT / 'assets/dungeon/hillside-village.json'
PHASES = ('forward', 'right_wide', 'reverse_near', 'left_far')
ROUTE_AGENTS = ('district-2-villager-01', 'district-3-villager-01',
                'district-5-villager-01', 'district-4-villager-01', 'villager-01')


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def prepare_scene(source, route=None):
    """Bind the original hero to the normal NPC navigator, retaining all actors.

    The navigation contract forbids one actor being both player and NPC. We give
    an existing villager the unused player controller and give the hero a patrol.
    The camera stays attached to the hero and no input drives the other controller.
    """
    scene = json.loads(source.read_text())
    nav = scene['traversal']['navigation']
    agents = nav['agents']
    player = scene['traversal']['player']
    if scene['camera'].get('follow') != player:
        raise ValueError('scene camera must follow the traversal player')
    by_name = {a['item']: a for a in agents}
    if route is None:
        route = [copy.deepcopy(by_name[name]['goal']) for name in ROUTE_AGENTS]
    if len(route) < 2 or any(len(p) != 3 or not all(isinstance(v, (int, float)) and math.isfinite(v) for v in p) for p in route):
        raise ValueError('route must contain at least two finite [x, y, z] points')
    stand_in = 'villager-01'
    if stand_in not in by_name:
        raise ValueError('scene lacks the benchmark stand-in villager-01')
    nav['agents'] = [a for a in agents if a['item'] != stand_in]
    nav['agents'].append({'item': player, 'goal': route[0], 'can_crouch': True,
                          'on_arrival': {'type': 'patrol', 'points': route[1:] + route[:1]}})
    scene['traversal']['player'] = stand_in
    # Preserve dependency resolution when the benchmark input lives elsewhere.
    for entry in scene.get('assets', []) + scene.get('packages', []):
        if entry.get('file'):
            entry['file'] = str((source.parent / entry['file']).resolve())
    actor_id = next(i+1 for i,item in enumerate(scene['items']) if item['name'] == player)
    return scene, actor_id, route


def percentile(values, p):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(len(ordered)*p)-1)]


def timing(samples, field):
    values = [s[field] for s in samples]
    return {'mean': statistics.mean(values), 'p50': percentile(values,.5),
            'p95': percentile(values,.95), 'p99': percentile(values,.99), 'max': max(values)}


def summarize(report):
    samples = report['samples']
    positions = [s['actor_position'] for s in samples]
    traveled = sum(math.dist(a,b) for a,b in zip(positions,positions[1:]))
    memory = [s for s in samples if 'resident_bytes' in s]
    phases = []
    for number, name in enumerate(PHASES):
        part = [s for s in samples if s['phase'] == number]
        if not part:
            continue
        phases.append({'name': name, 'samples': len(part),
                       'frame_ms': timing(part,'frame_ms'), 'gpu_ms': timing(part,'gpu_ms'),
                       'simulation_ms': timing(part,'worker_simulation_ms'),
                       'mean_submitted_triangles': statistics.mean(s['submitted_triangles'] for s in part),
                       'mean_visible_instances': statistics.mean(s['visible'] for s in part),
                       'start_position': part[0]['actor_position'], 'end_position': part[-1]['actor_position']})
    return {'throughput_fps': report['throughput_fps'], 'logical_size': report['logical_size'],
            'drawable_size': report['drawable_size'], 'msaa': report['msaa'],
            'swap_interval': report['swap_interval'], 'render_frame_ms': timing(samples,'frame_ms'),
            'update_ms': timing(samples,'update_ms'), 'prepare_ms': timing(samples,'prepare_ms'),
            'submit_ms': timing(samples,'submit_ms'),
            'gpu_ms': timing(samples,'gpu_ms'), 'worker_tick_ms_sampled': timing(samples,'worker_simulation_ms'),
            'snapshot_age_ms_sampled': timing(samples,'worker_snapshot_age_ms'),
            'worker_overruns_start': samples[0]['worker_overruns'],
            'worker_overruns_end': samples[-1]['worker_overruns'],
            'player_start': positions[0], 'player_end': positions[-1],
            'sampled_player_travel_world_units': traveled,
            'player_displacement_world_units': math.dist(positions[0],positions[-1]),
            'peak_process_rss_bytes': report['peak_process_rss_bytes'],
            'sampled_resident_bytes': {'min': min(s['resident_bytes'] for s in memory),
                                       'max': max(s['resident_bytes'] for s in memory)},
            'sampled_default_heap_live_bytes': {'min': min(s['default_heap_live_bytes'] for s in memory),
                                                'max': max(s['default_heap_live_bytes'] for s in memory)},
            'sampled_default_heap_live_blocks': {'min': min(s['default_heap_live_blocks'] for s in memory),
                                                 'max': max(s['default_heap_live_blocks'] for s in memory)},
            'renderer_buffer_capacity_bytes': report['dynamic_capacity_bytes'],
            'renderer_buffer_growths_during_measurement': report['measured_capacity_growths'],
            'max_texture_cache_bytes': max(s['texture_bytes'] for s in samples),
            'phases': phases}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene', type=Path, default=SCENE, help='Hillside-compatible scene')
    parser.add_argument('--binary', type=Path, default=ROOT / 'build/release/io')
    parser.add_argument('--output', type=Path, help='New output directory (default: timestamp under build/walkthrough)')
    parser.add_argument('--route', type=Path, help='JSON array of at least two [x,y,z] world-space navigation goals')
    parser.add_argument('--frames', type=int, default=3600, help='Measured frames; 3600 is about one minute at 60 Hz')
    parser.add_argument('--warmup', type=int, default=300)
    parser.add_argument('--display', type=int, default=0, help='SDL display index; usually 0 built-in, 1 external')
    parser.add_argument('--fullscreen', action='store_true')
    parser.add_argument('--no-hud', action='store_true')
    args = parser.parse_args()
    if not 4 <= args.frames <= 10000 or not 0 <= args.warmup <= 10000 or not 0 <= args.display <= 1000:
        parser.error('frames must be 4..10000, warmup 0..10000, and display 0..1000')
    source, binary = args.scene.resolve(), args.binary.resolve()
    if not binary.is_file():
        parser.error('binary not found; build first with make PROFILE=release build/release/io')
    route = json.loads(args.route.read_text()) if args.route else None
    scene, actor_id, route = prepare_scene(source, route)
    output = (args.output or ROOT / 'build/walkthrough' / dt.datetime.now().strftime('%Y%m%d-%H%M%S')).resolve()
    output.mkdir(parents=True, exist_ok=False)
    scene_file, raw_file = output / 'scene.json', output / 'raw.json'
    scene_file.write_text(json.dumps(scene,separators=(',',':'))+'\n')
    command = [str(binary),'--scene',str(scene_file),'--display',str(args.display),
               '--benchmark-out',str(raw_file),'--benchmark-realtime','--benchmark-vsync',
               '--benchmark-scene-distance','--benchmark-walkthrough',str(actor_id),
               '--warmup',str(args.warmup),'--benchmark-frames',str(args.frames)]
    if args.fullscreen: command.append('--fullscreen')
    if args.no_hud: command.append('--no-hud')
    manifest = {'source_scene':str(source),'source_scene_sha256':sha256(source),
                'benchmark_scene_sha256':sha256(scene_file),'binary':str(binary),'binary_sha256':sha256(binary),
                'platform':platform.platform(),'actor_id':actor_id,'route':route,'command':command,
                'camera_phases':list(PHASES)}
    (output/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
    print(f'Running walkthrough; output: {output}',flush=True)
    result = subprocess.run(command,cwd=ROOT,check=False)
    if result.returncode:
        raise SystemExit(f'Walkthrough stopped or failed (exit {result.returncode}); input and manifest remain in {output}')
    report = json.loads(raw_file.read_text())
    summary = summarize(report)
    (output/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
    print(f"Average frame throughput: {summary['throughput_fps']:.1f} FPS; sampled player travel: {summary['sampled_player_travel_world_units']:.1f} units")
    if summary['sampled_player_travel_world_units'] < 1:
        print('WARNING: the player barely moved during measurement; inspect the route, navigation, and warmup.')
    print(f'Wrote {output / "summary.json"} and {raw_file}')


if __name__ == '__main__':
    main()
