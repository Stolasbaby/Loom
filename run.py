import argparse
import json
import os
import pathlib
import statistics
import subprocess
import sys
import psutil

here = pathlib.Path(__file__).resolve().parent
root = pathlib.Path.cwd()
test_name = 'a_skipped_frame_releases_only_the_pictures_it_drops'
subset = 'kept_ranges_own_their_images_and_preserve_glyph_lifetimes'
order_test = 'color_glyphs_keep_paint_order_when_a_picture_page_is_reused'
refused_test = 'a_refused_list_drops_its_unpublished_pictures'
parser = argparse.ArgumentParser()
parser.add_argument('--base', default='4751b809c2827a49e90b0a2fbe194ddcafcc28f7')
parser.add_argument('--head', default='HEAD')
parser.add_argument('--runs', type=int, default=4)
args = parser.parse_args()

def git(*args):
    return subprocess.check_output(['git', *args], cwd=root).decode('utf-8')

def src(rev, name):
    return git('show', f'{rev}:Devkit/gpui/src/{name}')

def section(text, start, stop):
    begin = text.index(start)
    return text[begin:text.index(stop,begin+len(start))]

def block(text, start):
    begin = text.index(start)
    depth = 0
    for end in range(text.index('{',begin),len(text)):
        depth += int(text[end]=='{')-int(text[end]=='}')
        if depth == 0:
            return text[begin:end+1]+'\n'
    raise ValueError(start)

def load(name):
    return (here/name).read_text(encoding='utf-8')

def extracted(rev, tests):
    surface = src(rev,'v2/mod.rs')
    paint = src(rev,'v2/paint.rs')
    selected = ['a_frame_cut_before_its_pixels_draws_like_a_whole_one',
                'resource_lifetime_and_atomic_validation',
                'a_refused_frame_leaves_every_resource_as_it_was',
                'only_the_visible_part_of_a_picture_is_kept',
                'skipped_frame_preserves_resource_updates', test_name, order_test, refused_test]
    return '\n'.join([
        load('standins.rs'),
        'mod budget {',src(rev,'budget.rs').split('#[cfg(test)]')[0],'}',
        'mod v2 { use super::*; use self::damage::Damage; use self::frame::{Changes, Resources, Texture}; use self::list::List;',
        block(surface,'fn dimensions('),block(surface,'struct Surface {'),
        'mod frame {',src(rev,'v2/frame.rs'),'}',
        'mod list {',src(rev,'v2/list.rs').split('#[cfg(test)]')[0],'}',
        'mod damage {',src(rev,'v2/damage.rs').split('#[cfg(test)]')[0],'}',
        'impl Surface {',
        *(block(surface, f'    fn {fn}(') for fn in ('new','resize','stage','prepare','pending_bounds','read')),
        '}',
        'mod paint { use super::*; use frame::*; use gpui::ScaledPixels as Px; use std::ops::Range;',
        'mod slice { pub struct Outline; }',
        'mod cache {',src(rev,'v2/paint/cache.rs').split('pub(super) fn write_key(')[0],'}',
        'pub(super) use cache::{Cache, Map};',
        '''mod gpu { use super::*; pub type GpuTexture=usize;
        pub(super) fn ring(_: &mut MetalRenderer,_:&mut Scene,_:State,_:&Record,_:&mut Vec<f32>)->Result<()> {unreachable!()}
        pub(super) fn backdrop(_: &mut MetalRenderer,_:&mut Scene,_:State,_:&Record)->Result<()> {unreachable!()} }''',
        section(paint,'type Rect =','    fn paint_drop_shadows('),
        '''fn paint_quad(self,_:&mut Scene,_:&Record){unreachable!()}
        fn gradient(self,_:&mut Scene,_:&Record)->Result<()> {unreachable!()}
        }''',
        section(paint,"struct Painter<'a, 'b>","impl Painter<'_, '_> {\n    fn gradient("),
        '''impl Painter<'_, '_> {
            fn flush(&mut self)->Result<()>{Ok(())}
            fn group(&mut self,_:&mut Scene,_:State,_:usize)->Result<()> {unreachable!()}
            fn gradient(&mut self,_:&mut Scene,_:State,_:&Record)->Result<()> {unreachable!()}
        }''',
        block(paint,'pub(super) fn paint('),'}',
        'mod probe {', tests.split('#[test]')[0],
        block(tests,'fn picture('),block(tests,'fn upload_picture('),
        *('#[test]\n'+block(tests,'fn '+fn+'(') for fn in selected),
        load('probe.rs'),'}',
        'pub(super) fn run(){probe::run()} } fn main(){v2::run()}',
    ])

def build(tag,rev,tests):
    code = extracted(rev,tests)
    (here/f'{tag}.rs').write_text(code,encoding='utf-8')
    rustc = ['rustc','--edition=2024','-O',f'{tag}.rs','-C','debuginfo=0','-C','strip=symbols']
    subprocess.run([*rustc,'-o',f'{tag}.exe'],cwd=here,check=True)
    subprocess.run([*rustc,'--test','-o',f'{tag}_tests.exe'],cwd=here,check=True)

def test(tag,*flags,expected_red=False):
    result = subprocess.run([str(here/f'{tag}_tests.exe'),*flags,'--test-threads=1'],cwd=here,capture_output=True,text=True)
    print(result.stdout, result.stderr, flush=True)
    if expected_red:
        if result.returncode==0 or expected_red not in result.stdout:
            raise AssertionError(f'Missing expected failure: {expected_red}')
    else:
        result.check_returncode()

def run(tag,scenario,n):
    with subprocess.Popen([str(here/f'{tag}.exe'),scenario,str(n)],cwd=here,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as p:
        line=p.stdout.readline()
        if not line:
            raise AssertionError(f'{tag} {scenario} terminated prematurely')
        info=psutil.Process(p.pid).memory_info()
        p.communicate(input='\n',timeout=20)
        assert p.returncode==0
        return dict(tag=tag,case=scenario,count=n,peak_wset=info.peak_wset,**json.loads(line))

base=git('rev-parse',args.base).strip()
head=git('rev-parse',args.head).strip()
version=subprocess.check_output(['rustc','-V']).decode().strip()
print(f'{version}\nbase={base} head={head}',flush=True)
tests=src(head,'v2/tests.rs')
for tag,rev in [('base',base),('head',head)]:
    build(tag,rev,tests)
test('base','--skip',test_name,'--skip',subset,'--skip',order_test,'--skip',refused_test)
test('base',test_name,expected_red='assertion failed: old.upgrade().is_none()')
test('base',order_test,expected_red='at (10,2) expected [255, 0, 0, 255], got [0, 0, 255, 255]')
test('base',refused_test,expected_red='assertion failed: s.spare.items.is_empty()')
test('head')
results=[]
for scenario,n,expected in [('queued',1,(36,24)),('queued',4,(144,96)),('release',4,(96,48)),('mixed',4,(96,72)),('drawn',4,(96,96))]:
    samples={'base':[], 'head':[]}
    for idx in range(args.runs):
        order = ['base','head'] if idx%2==0 else ['head','base']
        for tag in order:
            value=run(tag,scenario,n)
            samples[tag].append(value)
            results.append(value)
    if not args.runs:
        continue
    for tag,target in zip(('base','head'),expected):
        runs=samples[tag]
        assert all(x['peak']==target*1048576 for x in runs)
        assert all(x['uploads']==samples['base'][0]['uploads'] and x['removed']==x['uploads'] for x in runs)
        peaks=[x['peak_wset']/1048576 for x in runs]
        live=[x/1048576 for x in runs[0]['live']]
        print(f"{scenario:8} {n} {tag} peak={target} MiB, live={live}, uploads={runs[0]['uploads']}, process peak working set median={statistics.median(peaks):.2f} MiB range={min(peaks):.2f}..{max(peaks):.2f}",flush=True)
for op in (0,8):
    for turn in range(args.runs):
        for tag in (('base','head') if turn%2==0 else ('head','base')):
            value=run(tag,'refused',op)
            assert value['leftover']==(12*1048576 if tag=='base' else 0)
            results.append(value)
    print(f'rejected frame (op {op}): {args.runs} pairs, unpublished pixel buffers: 12 -> 0 MiB')
if results:
    (here/'results.json').write_text(json.dumps(dict(base=base,head=head,version=version,samples=results),indent=2),encoding='utf-8')
