#!/usr/bin/env python3
"""Resume una sesión de Stalker para revisar una grabación de prueba.

    python3 scripts/review-session.py                      la última sesión de ~/Movies/Stalker
    python3 scripts/review-session.py RUTA.stalker         esa sesión
    python3 scripts/review-session.py --library CARPETA    la última sesión de otra biblioteca

Sólo lee: nunca escribe en la sesión. Usa ffprobe si está instalado para medir los archivos.
"""
import json
import shutil
import subprocess
import sys
from pathlib import Path


def seconds(t):
    return t['value'] / t['timescale'] if isinstance(t, dict) and t.get('timescale') else None


def probe(path):
    if not shutil.which('ffprobe') or not path.exists():
        return None
    out = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration:stream=codec_type,codec_name,channels',
                          '-of', 'json', str(path)], capture_output=True, text=True)
    try:
        data = json.loads(out.stdout)
    except ValueError:
        return None
    streams = ', '.join(f"{s.get('codec_type')}:{s.get('codec_name')}" + (f"×{s['channels']}" if s.get('channels') else '')
                        for s in data.get('streams', []))
    duration = float(data.get('format', {}).get('duration', 0) or 0)
    return duration, streams


def latest(library):
    sessions = sorted((p for p in library.glob('*.stalker') if p.is_dir()), key=lambda p: p.stat().st_mtime)
    return sessions[-1] if sessions else None


def main():
    args = sys.argv[1:]
    if args[:1] == ['--library'] and len(args) == 2:
        session = latest(Path(args[1]).expanduser())
    elif len(args) == 1:
        session = Path(args[0]).expanduser()
    elif not args:
        session = latest(Path('~/Movies/Stalker').expanduser())
    else:
        print(__doc__)
        return 2
    if not session or not (session / 'manifest.json').exists():
        print('No encontré una sesión con manifest.json.')
        return 1
    m = json.loads((session / 'manifest.json').read_text())
    ok = lambda good: '✅' if good else '⚠️ '
    duration = seconds(m.get('duration'))
    print(f'Sesión: {session.name}')
    print(f"{ok(m.get('status') == 'completed')} status: {m.get('status')} · duración {duration:.1f} s" if duration
          else f"{ok(False)} status: {m.get('status')} · sin duración")
    if m.get('warnings'):
        print(f"⚠️  avisos: {m['warnings']}")

    print('\nPistas')
    for t in m.get('tracks', []):
        line = f"  {t['id']:<12} {t.get('relativePath', '')}"
        if t.get('channels'):
            line += f" · {t['channels']} canal(es)"
        if 'inputs' in t:
            line += f" · inputs {t['inputs']}"
        if 'deviceChannels' in t:
            line += f" · el aparato entrega {t['deviceChannels']}"
        dropped = t.get('droppedSamples', 0)
        line += f" · descartadas {dropped}"
        print(('  ' if dropped == 0 and not t.get('issue') else '⚠️') + line[1:])
        if t.get('issue'):
            print(f"      ⚠️  issue: {t['issue']}")
        if t.get('gaps'):
            print(f"      huecos: {len(t['gaps'])}")
        if t.get('segment', 1) > 1:
            print(f"      segmento {t['segment']} (cambió el dispositivo)")
        if 'activity' in t:
            spans = t['activity']
            total = sum((seconds(s['end']) or 0) - (seconds(s['start']) or 0) for s in spans)
            print(f"      actividad: {len(spans)} tramo(s), {total:.1f} s")

    screen_audio = m.get('screenAudio') or {}
    if screen_audio:
        print(f"\nAudio dentro de screen.mov: method = {screen_audio.get('method')}"
              + ('  (live es lo esperado)' if screen_audio.get('method') == 'live' else '  ⚠️ anotar en la validación'))
    voice = (m.get('outputs') or {}).get('voiceRendering')
    if voice:
        print(f"\nVoz (mic.wav): nivel {voice.get('level')} · entrada {voice.get('channel')} · medida "
              f"{voice.get('measuredSpeechDB', 0):.1f} dBFS → objetivo {voice.get('targetDB')} · ganancia "
              f"{voice.get('appliedGainDB', 0):+.1f} dB · muestras limitadas {voice.get('limitedSamples')}")

    print('\nArchivos')
    files = ['screen.mov', 'mic.wav', 'mic.caf'] + [str(p.relative_to(session)) for p in sorted((session / 'sources').glob('*'))]
    for name in files:
        path = session / name
        if not path.exists():
            continue
        size = path.stat().st_size / 1e6
        measured = probe(path)
        extra = ''
        if measured:
            extra = f" · {measured[0]:.2f} s · {measured[1]}"
            if duration and name in ('screen.mov', 'mic.wav') and abs(measured[0] - duration) > 0.5:
                extra += '  ⚠️ largo distinto a la sesión'
        print(f'  {name:<22} {size:9.1f} MB{extra}')
    if not shutil.which('ffprobe'):
        print('  (sin ffprobe: no medí duraciones; `brew install ffmpeg` para medirlas)')

    for extra in ('events.ndjson', 'highlights.json', 'scene.ndjson'):
        path = session / extra
        if path.exists():
            if extra.endswith('.ndjson'):
                lines = [json.loads(l) for l in path.read_text().splitlines() if l.strip()]
                kinds = {}
                for line in lines:
                    kinds[line.get('type')] = kinds.get(line.get('type'), 0) + 1
                print(f'  {extra:<22} {len(lines)} líneas · {kinds}')
            else:
                print(f'  {extra:<22} {path.stat().st_size / 1e3:.1f} KB')
    return 0


if __name__ == '__main__':
    sys.exit(main())
