"""Run Village Life with no renderer, validate changes and build the offline viewer."""
import argparse
import json
from pathlib import Path
import subprocess
import os
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]


def validate_news(report):
    """Rebuild each personal history in delivery order, including forgetting."""
    retention = []
    roots = {}
    memories = [{} for _ in report['initial']]
    for day in report['days']:
        for m in memories:
            for key in list(m):
                if day['day'] - roots[key]['day'] >= 4:
                    del m[key]
        rows = day.get('news', [])
        attended = {(e['listener'], e['temple']) for e in day['events'] if e['topic'] == 'sermon'}
        for index, row in enumerate(rows):
            key, speaker, partner = row['id'], row['speaker'], row['partner']
            audience, path = row['audience'], row['path']

            def require(ok):
                if not ok:
                    raise ValueError(f"Invalid information trail on day {day['day']}, entry {index}, fact {key}")

            require(len(set(audience)) == len(audience) and speaker in audience)
            require(all(0 <= i < len(memories) for i in audience))
            require(partner is None or partner in audience and partner != speaker)
            require(len(row['line']) <= 47 and row['line'].isascii())
            reply = row['reply_to']
            if reply is not None:
                require(0 <= reply < index)
                first = rows[reply]
                require(first['speaker'] == partner and first['partner'] == speaker)
                if row['act'] != 'answer':
                    require(first['path'] and first['id'] == key and not row['learned'] and not path)
                    continue
                require(first['act'] == 'faith')
            if path:
                require(row['act'] in ('report', 'check_in') and 1 <= len(path) <= 3)
                require(memories[speaker].get(key) == path and partner not in path)
                require(roots[key]['tag'] == row['tag'] and roots[key]['temple'] == row['temple'])
                require((row['act'] == 'check_in') == (partner == roots[key]['speaker']))
            else:
                require(key not in roots and row['act'] in ('attend', 'faith', 'answer'))
                roots[key] = dict(row, day=day['day'])
                if row['act'] == 'attend':
                    require((speaker, row['temple']) in attended)
                    attended.remove((speaker, row['temple']))
            learned = [i for i in audience if key not in memories[i] and i not in path]
            require(learned == row['learned'])
            for i in learned:
                m = memories[i]
                if len(m) == 48:
                    del m[next(iter(m))]
                m[key] = path + [i]
        retention.append(dict(slots=sum(map(len, memories)), facts=len(set().union(*memories)),
                              peak_per_person=max(map(len, memories))))
        if 'news' in day and attended:
            raise ValueError(f"Missing attendance observations on day {day['day']}")
    return retention


def validate(report):
    """Replay the journal independently. A silent score update is a bug."""
    retention = validate_news(report)
    scores = [p['devotion'] for p in report['initial']]
    names = [p['name'] for p in report['initial']]
    for day in report['days']:
        credited = set()
        for e in day['events']:
            i, k = e['listener'], e['temple']
            if e['before'] != scores[i] or not all(0 <= x <= 100 for x in e['after']):
                raise ValueError(f"Day {day['day']} invalid change for {names[i]}")
            if e['topic'] == 'sermon':
                if i in credited or day['heard'][i] != k or day['chosen'][i] != k:
                    raise ValueError(f"Invalid attendance credit for {names[i]}")
                credited.add(i)
            elif not (e['line'] and e['answer'] and e['source'] != i):
                raise ValueError(f"Missing exchange for {names[i]}")
            scores[i] = e['after']
        if scores != [p['devotion'] for p in day['people']]:
            raise ValueError(f"Unexplained change on day {day['day']}")
    return retention


def write_report(report, output):
    retention = validate(report)
    if "news" in report["days"][0]:
        report["retention"] = retention
    output.parent.mkdir(parents=True, exist_ok=True)
    data = json.dumps(report, ensure_ascii=True, separators=(',',':'))
    output.with_suffix('.json').write_text(data+'\n')
    template = Path(__file__).with_name('village_week.html').read_text()
    dest = output.with_suffix('.html')
    dest.write_text(template.replace('/*REPORT*/', data.replace('<', r'\u003c')))
    print(dest.resolve())


def measure(binary, days, scene, mode):
    # Direct child only. Avoid measuring Cargo or cumulative child high-water marks.
    with tempfile.TemporaryFile() as out:
        start = time.perf_counter()
        with subprocess.Popen([binary, '--'+mode, str(days), scene.resolve()],
                              cwd=ROOT, stdout=out) as child:
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
            if child.returncode:
                raise RuntimeError(f'{mode} run exited with {child.returncode}')
        elapsed = time.perf_counter() - start
        out.seek(0)
        report = json.load(out)
    report['performance'] = dict(wall_seconds=elapsed, cpu_seconds=usage.ru_utime+usage.ru_stime,
                                 peak_mib=usage.ru_maxrss/(1048576 if sys.platform == 'darwin' else 1024))
    return report


def compare(loaded, unloaded, output):
    if (loaded['initial'] != unloaded['initial'] or loaded['temples'] != unloaded['temples']
            or len(loaded['days']) != len(unloaded['days'])):
        raise ValueError('Incompatible starting populations, temples or run lengths')
    data = json.dumps([loaded, unloaded], ensure_ascii=True, separators=(',', ':'))
    template = Path(__file__).with_name('village_compare.html').read_text()
    dest = output.with_suffix('.html')
    dest.write_text(template.replace('/*REPORTS*/', data.replace('<', r'\u003c')))
    print(dest.resolve())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('days', nargs='?', type=int, default=7)
    parser.add_argument('--scene', type=Path, default=ROOT/'assets/dungeon/village-life.json')
    parser.add_argument('--replay', type=Path, help='Render an existing JSON run')
    parser.add_argument('--output', type=Path, default=ROOT/'build/village-week')
    group = parser.add_mutually_exclusive_group()
    group.add_argument('--unloaded', action='store_true', help='Run without models or a physical world')
    group.add_argument('--compare', action='store_true', help='Run both modes serially and compare')
    args = parser.parse_args()
    if args.replay:
        if args.compare or args.unloaded:
            parser.error('Replay takes its mode from the recorded file')
        write_report(json.loads(args.replay.read_text()), args.output)
        return
    if not 1 <= args.days <= 365:
        parser.error('days must be between 1 and 365')
    subprocess.run(['cargo','build','-j1','--release','-p','io','--bin','village-week'],
                   check=True,cwd=ROOT)
    binary = Path(os.environ.get('CARGO_TARGET_DIR', ROOT/'target'))
    binary = ROOT/binary/'release'/'village-week'
    if args.compare:
        loaded = measure(binary,args.days,args.scene,'loaded')
        unloaded = measure(binary,args.days,args.scene,'unloaded')
        for report in [loaded,unloaded]:
            write_report(report,args.output.with_name(args.output.name+'-'+report['mode']))
        compare(loaded,unloaded,args.output)
    else:
        mode = 'unloaded' if args.unloaded else 'loaded'
        write_report(measure(binary,args.days,args.scene,mode),args.output)


if __name__ == '__main__':
    main()
