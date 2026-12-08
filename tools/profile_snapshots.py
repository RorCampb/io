#!/usr/bin/env python3
"""Compare opt-in CPU/allocation traces for the village, no crowd and minimal world."""
import argparse
import copy
import datetime as dt
import hashlib
import json
import math
import platform
import statistics
import subprocess
from collections import defaultdict
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
SCENE=ROOT/'assets/dungeon/hillside-village.json'
PROFILE=ROOT/'target/release/io-snapshot-profile'
PROBE=ROOT/'target/release/io-worker-probe'


def sha(path): return hashlib.sha256(path.read_bytes()).hexdigest()
def percentile(values,p):
    values=sorted(values)
    return values[max(0,math.ceil(len(values)*p)-1)]


def scene_variants(path):
    original=json.loads(path.read_text())
    full=copy.deepcopy(original)
    for item in full.get('assets',[])+full.get('packages',[]):
        if item.get('file'): item['file']=str((path.parent/item['file']).resolve())
    empty=copy.deepcopy(full)
    navigation=empty['traversal']['navigation']
    names={a['item'] for a in navigation['agents']}
    navigation['agents']=[]
    empty['items']=[i for i in empty['items'] if i['name'] not in names]
    minimal={'version':1,'origin':[0,0,0],'dimensions':[40,40,20],
             'simulation':{'tick_hz':original['simulation']['tick_hz']},
             'camera':{'target':[20,20,0],'zoom':2,'render_distance':50},
             'assets':[{'name':'box','builtin':'box'}],
             'items':[{'name':'box','asset':'box','position':[20,20,0]}]}
    return {'village':full,'no-crowd':empty,'minimal':minimal},len(names)


def summarize(data):
    profile=data['snapshot_profile']; duration=profile['measurement_wall_seconds']; events=profile['events']
    grouped=defaultdict(list)
    for event in events: grouped[(event['context'],event['role'],event['phase'])].append(event)
    groups=[]
    for (context,role,phase),values in sorted(grouped.items()):
        cpus=[x['cpu_ns'] for x in values]
        if any(x is None for x in cpus): raise ValueError('thread CPU clock returned unavailable')
        wall=[x['wall_ns'] for x in values]
        total=sum(cpus)
        groups.append({'context':context,'role':role,'phase':phase,'events':len(values),
            'cpu_ms_total':total/1e6,'cpu_percent_one_core':100*total/(duration*1e9),
            'cpu_ms_mean':statistics.mean(cpus)/1e6,'cpu_ms_p50':percentile(cpus,.5)/1e6,
            'cpu_ms_p95':percentile(cpus,.95)/1e6,'cpu_ms_p99':percentile(cpus,.99)/1e6,
            'wall_ms_mean':statistics.mean(wall)/1e6,'wall_ms_p95':percentile(wall,.95)/1e6,
            'allocation_calls_total':sum(x['allocation_calls'] for x in values),
            'allocation_calls_per_second':sum(x['allocation_calls'] for x in values)/duration,
            'allocated_bytes_total':sum(x['allocated_bytes'] for x in values),
            'allocated_bytes_per_second':sum(x['allocated_bytes'] for x in values)/duration,
            'deallocation_calls_total':sum(x['deallocation_calls'] for x in values),
            'deallocated_bytes_total':sum(x['deallocated_bytes'] for x in values),
            'reallocation_calls_total':sum(x['reallocation_calls'] for x in values),
            'reallocated_bytes_total':sum(x['reallocated_bytes'] for x in values)})
    return {'measurement_wall_seconds':duration,'events':len(events),'tick_hz':data['tick_hz'],
            'world_items':data['world_items'],'published_poses':data['published_poses'],
            'completed_tick_including_warmup':data['completed_tick'],'overruns_including_warmup':data['overruns'],
            'cpu_frames_over_16_67_ms_including_warmup':data['cpu_frames_over_16_67_ms'],
            'groups':groups}


def snapshot_summary(data):
    samples=[x['snapshot_ms'] for x in data['observed_ticks'] if x['tick']]
    return {'samples':len(samples),'mean_ms':statistics.mean(samples),'p95_ms':percentile(samples,.95),
            'completed_tick':data['completed_tick'],'overruns':data['overruns']}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scene',type=Path,default=SCENE)
    parser.add_argument('--seconds',type=int,default=12,help='Measured seconds at 60 probe polls per second')
    parser.add_argument('--warmup-seconds',type=int,default=3)
    parser.add_argument('--repeats',type=int,default=1)
    parser.add_argument('--cases',nargs='+',choices=['village','no-crowd','minimal'],
                        default=['village','no-crowd','minimal'])
    parser.add_argument('--output',type=Path)
    args=parser.parse_args()
    if args.seconds<1 or args.warmup_seconds<0 or args.repeats<1 or (args.seconds+args.warmup_seconds)*60>36000:
        parser.error('invalid duration, warmup, or repeat count')
    for binary in (PROFILE,PROBE):
        if not binary.is_file():parser.error(f'{binary} missing: see docs/benchmarking.md for build commands')
    source=args.scene.resolve(); variants,removed=scene_variants(source)
    out=(args.output or ROOT/'build/snapshot-profiler'/dt.datetime.now().strftime('%Y%m%d-%H%M%S')).resolve()
    out.mkdir(parents=True,exist_ok=False)
    manifest={'source_scene':str(source),'source_sha256':sha(source),'platform':platform.platform(),
              'profile_binary_sha256':sha(PROFILE),'probe_binary_sha256':sha(PROBE),
              'measured_seconds':args.seconds,'warmup_seconds':args.warmup_seconds,
              'repeats':args.repeats,'removed_npcs':removed,'runs':[]}
    for name,scene in variants.items():
        if name not in args.cases: continue
        path=out/f'{name}-scene.json';path.write_text(json.dumps(scene,separators=(',',':'))+'\n')
        for repeat in range(1,args.repeats+1):
            for mode,binary in [('unprofiled',PROBE),('profiled',PROFILE)]:
                stem=f'{name}-{repeat}-{mode}'
                cmd=[str(binary),str(path)]
                if mode=='profiled':cmd += [str(args.seconds*60),str(args.warmup_seconds*60)]
                else:cmd += [str((args.seconds+args.warmup_seconds)*60)]
                print('Running',stem,flush=True)
                with open(out/(stem+'.json'),'w') as stdout,open(out/(stem+'.log'),'w') as stderr:
                    result=subprocess.run(cmd,cwd=ROOT,stdout=stdout,stderr=stderr)
                if result.returncode:raise SystemExit(f'{stem} failed ({result.returncode}); see {out / (stem+".log")}')
                data=json.loads((out/(stem+'.json')).read_text())
                summary=summarize(data) if mode=='profiled' else snapshot_summary(data)
                (out/(stem+'-summary.json')).write_text(json.dumps(summary,indent=2)+'\n')
                manifest['runs'].append({'case':name,'repeat':repeat,'mode':mode,'scene_sha256':sha(path),
                                         'raw':stem+'.json','summary':stem+'-summary.json'})
                (out/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
                if mode=='profiled':
                    pub=[x for x in summary['groups'] if x['context']=='publication' and x['phase'] in ('clone_game','collect_update')]
                    print('  publication CPU: %.2f%% of one logical core; events: %d' %
                          (sum(x['cpu_percent_one_core'] for x in pub),summary['events']),flush=True)
                else:print('  snapshot elapsed mean %.3f ms p95 %.3f ms' % (summary['mean_ms'],summary['p95_ms']),flush=True)
    print('Results:',out,flush=True)


if __name__=='__main__':main()
