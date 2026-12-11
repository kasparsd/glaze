#!/usr/bin/env python3
"""Render the app icon in every palette, appearance and size, with real Liquid Glass.

Reads src/lib/model/palettes.json, writes public/icons/<palette>/<rendition>-<px>.webp and
refreshes the macOS app's AppIcon.icon from the first (default) palette.
Needs Xcode 26+ (Icon Composer's ictool) and ImageMagick.
"""
import json
import pathlib
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor

MOCKS = pathlib.Path(__file__).resolve().parent.parent
APP_ICON = MOCKS.parent / 'glaze-macos/Resources/AppIcon.icon'
DEVELOPER = pathlib.Path(subprocess.check_output(['xcode-select', '-p'], text=True).strip())
ICTOOL = DEVELOPER.parent / 'Applications/Icon Composer.app/Contents/Executables/ictool'
RENDITIONS = ['Default', 'Dark', 'ClearLight', 'ClearDark', 'TintedLight', 'TintedDark']
SIZES = [16, 32, 64, 128, 256, 512, 1024]

GLAZE = ('M10 31C10 19 20 10 32 10S54 19 54 31C54 35 51.5 37 48.5 37C45.5 37 45 34 42 34C38.5 34 40 44 35.5 44'
         'C31 44 32.5 34 29 34C25.5 34 25.5 39 21.5 39C18 39 18 35.5 14.5 35.5C12 35.5 10 34 10 31Z')
CUP = 'M15.4 33L19.2 52.5Q20 56.5 23.5 56.5H40.5Q44 56.5 44.8 52.5L48.6 33Z'


def svg(body):
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">'
            f'<g transform="translate(64 46.5) scale(14)">{body}</g></svg>')


# Flat shapes only: the system adds shadows and highlights.
LAYERS = {
    'shine': svg('<path d="M17.8 26.2C19.3 21.2 22.8 18 27.6 16.5" fill="none" stroke="#fff" stroke-width="4" stroke-linecap="round"/>'),
    'glaze': svg(f'<path d="{GLAZE}" fill="#fff"/>'),
    'pleats': svg('<path d="M24.5 42L26.5 52M32 48V52M39.5 42L37.5 52" fill="none" stroke="#000" stroke-width="3" stroke-linecap="round"/>'),
    'cup': svg(f'<path d="{CUP}" fill="#000"/>'),
}


def srgb(hex_colour):
    channels = (int(hex_colour[i:i + 2], 16) / 255 for i in (1, 3, 5))
    return 'srgb:' + ','.join(f'{c:.4f}' for c in channels) + ',1.0000'


def gradient(pair):
    return {'linear-gradient': [srgb(c) for c in pair]}


def write_icon(path, palette):
    (path / 'Assets').mkdir(parents=True, exist_ok=True)
    for name, body in LAYERS.items():
        (path / 'Assets' / f'{name}.svg').write_text(body)

    def layer(name, fill, grey, glass=True):
        # "tinted" also drives the clear looks; greys keep the parts apart there.
        return {'image-name': f'{name}.svg', 'name': name, 'glass': glass, 'fill-specializations': [
            {'value': fill}, {'appearance': 'tinted', 'value': {'solid': f'gray:{grey:.3f},1.000'}}]}

    def group(name, layers, shadow, translucency):
        return {'name': name, 'layers': layers, 'shadow': {'kind': 'neutral', 'opacity': shadow}, 'specular': True,
                'translucency': {'enabled': translucency > 0, 'value': translucency}}

    document = {
        'fill-specializations': [{'value': gradient(palette['bg'])}, {'appearance': 'dark', 'value': gradient(palette['bgDark'])}],
        'groups': [
            group('Glaze', [layer('shine', {'solid': srgb(palette['shine'])}, .45, False),
                            layer('glaze', gradient(palette['glaze']), 1.0)], .45, 0),
            group('Cup', [layer('pleats', {'solid': srgb(palette['pleat'])}, .25, False),
                          layer('cup', gradient(palette['cup']), .55)], .35, .2),
        ],
        'supported-platforms': {'squares': 'shared'},
    }
    (path / 'icon.json').write_text(json.dumps(document, indent=2) + '\n')


def render(job):
    icon, out, rendition, size, scratch = job
    png = scratch / f'{icon.stem}-{rendition}-{size}.png'
    subprocess.run([ICTOOL, icon, '--export-image', '--output-file', png, '--platform', 'macOS', '--rendition', rendition,
                    '--width', str(size), '--height', str(size), '--scale', '1'], check=True, capture_output=True)
    subprocess.run(['magick', png, '-quality', '90', '-define', 'webp:alpha-quality=100', out / f'{rendition}-{size}.webp'], check=True)


def main():
    palettes = json.loads((MOCKS / 'src/lib/model/palettes.json').read_text())
    write_icon(APP_ICON, palettes[0])
    with tempfile.TemporaryDirectory() as tmp:
        scratch = pathlib.Path(tmp).resolve()
        jobs = []
        for palette in palettes:
            icon = scratch / f"{palette['id']}.icon"
            write_icon(icon, palette)
            out = MOCKS / 'public/icons' / palette['id']
            out.mkdir(parents=True, exist_ok=True)
            jobs += [(icon, out, r, s, scratch) for r in RENDITIONS for s in SIZES]
        with ThreadPoolExecutor(6) as pool:
            list(pool.map(render, jobs))
    print(f'rendered {len(jobs)} icons')


if __name__ == '__main__':
    main()
