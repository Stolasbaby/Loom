"""Compile the Loom text paths against an existing release build of GPUI."""
import argparse
import hashlib
import os
from pathlib import Path
import statistics
import subprocess as sp
import tomllib


PIN = '7f73dec971bfbb0be7742f8819d113a6368c4b44'
BASE = '4751b809c2827a49e90b0a2fbe194ddcafcc28f7'
ROOT = Path(__file__).resolve().parent
OUT = ROOT / 'out'
BIN = OUT / ('proof.exe' if os.name == 'nt' else 'proof')


def block(source, marker):
    start = source.index(marker)
    level = 0
    for i in range(source.index('{', start), len(source)):
        level += int(source[i] == '{') - int(source[i] == '}')
        if not level:
            return source[start:i + 1] + '\n'
    raise ValueError(marker)


def extract(loom):
    path = 'Devkit/gpui/src/v2'
    def base(name):
        return sp.check_output(['git', '-C', loom, 'show', f'{BASE}:{path}/{name}'], encoding='utf8')
    old = base('paint.rs')
    new = (loom / path / 'paint.rs').read_text(encoding='utf8')
    frame = (loom / path / 'frame.rs').read_text(encoding='utf8')
    assert PIN in (loom / 'Devkit/gpui/Cargo.lock').read_text(encoding='utf8')
    assert frame == base('frame.rs'), 'Check frame.rs changes before sharing the fixture types'
    shared = ['struct Shape {', 'struct State {', 'fn rect(', 'fn mask(', 'fn sprite(']
    assert all(block(old, p) == block(new, p) for p in shared)
    before, after = (block(s, 'fn text(') for s in (old, new))
    assert before != after, 'Supply a checkout containing the candidate State::text'
    for label, code in [('base', before), ('candidate', after)]:
        print(f'{label} State::text SHA256 {hashlib.sha256(code.encode()).hexdigest()}')
    rust = [block(frame, t) for t in ['fn word(', 'fn scalar(', 'fn floats<', 'struct Glyph {',
                                     "struct Record<'a>", "impl<'a> Record<'a>"]]
    rust += [block(new, '#[derive(Clone, Copy)]\nstruct Shape {'), block(new, 'fn rect('),
             block(new, '#[derive(Clone, Copy)]\nstruct State {'), 'impl State {',
             block(new, 'fn mask('), block(new, 'fn sprite('),
             before.replace('fn text(', 'fn before(', 1), after, '}']
    (OUT / 'extracted.rs').write_text('\n'.join(rust), encoding='utf8')


def compile_probe(release):
    dirs = [p for p in [release / 'deps', *release.glob('build/*/*/out'), *release.glob('build/*/out')] if p.is_dir()]
    libs = [lib for d in dirs for lib in d.glob('libgpui-*.rlib')]
    def matching(lib):
        source = lib.with_name(lib.stem[3:] + '.d')
        return source.exists() and PIN[:7] in source.read_text(encoding='utf8', errors='replace')
    gpui = max(filter(matching, libs), key=lambda p: p.stat().st_mtime)
    skia = max((f for d in dirs for f in d.glob('libtiny_skia-*.rlib')), key=lambda p: p.stat().st_mtime)
    print('Linked:', gpui.name, skia.name)
    flags = ['--edition=2024', '-O', '--extern', f'gpui={gpui}', '--extern', f'tiny_skia={skia}']
    for path in sorted(dirs):
        if any(path.glob('*.rlib')) or any(path.glob('*.dll')) or any(path.glob('*.dylib')) or any(path.glob('*.so')):
            flags += ['-Ldependency=' + (os.path.relpath(path, ROOT) if path.drive == ROOT.drive else str(path))]
    args = OUT / 'rustc.args'
    args.write_text('\n'.join(flags) + '\n', encoding='utf8', newline='\n')
    env = dict(os.environ, TMP=str(OUT), TEMP=str(OUT), TMPDIR=str(OUT))
    try:
        sp.run(['rustc', '@' + str(args), 'proof.rs', '-o', BIN], env=env, cwd=ROOT, check=True)
    finally:
        args.unlink(missing_ok=True)


def memory(case, mode):
    import psutil
    with sp.Popen([BIN, 'memory', case, mode], stdin=sp.PIPE, stdout=sp.PIPE, text=True) as child:
        def step():
            assert child.stdout.readline().strip() == 'ready'
            rss = psutil.Process(child.pid).memory_info().rss
            child.stdin.write('\n')
            child.stdin.flush()
            return rss
        start = step()
        held = step()
        assert child.wait() == 0
        return (held - start) / 1048576


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('loom', type=Path)
    parser.add_argument('--release', type=Path)
    parser.add_argument('--memory', action='store_true', help='Measure working sets with psutil')
    parser.add_argument('--cpu', type=int, help='Pin the timing runs to one logical CPU with psutil')
    parser.add_argument('--check-only', action='store_true')
    args = parser.parse_args()
    OUT.mkdir(exist_ok=True)
    toolchain = tomllib.loads((args.loom / 'Devkit/gpui/rust-toolchain.toml').read_text(encoding='utf8'))
    os.environ.setdefault('RUSTUP_TOOLCHAIN', toolchain['toolchain']['channel'])
    print(sp.check_output(['rustc', '-V'], text=True).strip(), 'GPUI', PIN, 'Loom base', BASE)
    extract(args.loom.resolve())
    compile_probe((args.release or args.loom / 'Devkit/gpui/target/release').resolve())
    red = sp.run([BIN, 'negative'], text=True, stdout=sp.PIPE, stderr=sp.STDOUT)
    assert red.returncode != 0 and 'overlap reversed' in red.stdout, red.stdout
    print('Expected base failure: overlap reversed' + red.stdout.split('overlap reversed', 1)[1].splitlines()[0], flush=True)
    sp.run([BIN, 'check'], check=True)
    if args.check_only:
        return
    if args.cpu is not None:
        import psutil
        psutil.Process().cpu_affinity([args.cpu])
        print('Logical CPU:', args.cpu, flush=True)
    sp.run([BIN, 'bench'], check=True)
    if args.memory:
        for case in ('ordinary', 'sparse', 'alternating', 'overlap'):
            samples = {'base': [], 'candidate': []}
            for mode in ['base', 'candidate', 'candidate', 'base'] * 2:
                samples[mode].append(round(memory(case, mode), 3))
            print(case, 'RSS increase (MiB), median for 128 scenes:',
                  *(statistics.median(x) for x in samples.values()), samples, flush=True)


if __name__ == '__main__':
    main()
