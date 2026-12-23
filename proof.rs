#![allow(dead_code)]

extern crate gpui;
extern crate tiny_skia;

use gpui::{
    AtlasTextureId, AtlasTextureKind, AtlasTile, Bounds, ContentMask, CornerCurve, Corners,
    DevicePixels, Hsla, MonochromeSprite, PolychromeSprite, PrimitiveBatch, ScaledPixels as Px,
    Scene, SpriteAnimationId, TileId, point, rgba, size,
};
use std::{hint::black_box, io::Write, rc::Rc, time::Instant};
use tiny_skia::Transform;

type Rect = Bounds<Px>;
type Radii = Corners<Px>;
struct Texture {
    tile: AtlasTile,
}
include!("out/extracted.rs");

type Paint = fn(State, &mut Scene, &Record, &mut Vec<Rc<[Glyph]>>);
const MODES: [Paint; 2] = [State::before, State::text];

#[derive(Clone, Copy, Debug)]
enum Ink {
    M(u32),
    C(u32),
}
use Ink::*;

impl Ink {
    fn texture(self) -> AtlasTextureId {
        let (kind, index) = match self {
            M(i) => (AtlasTextureKind::Monochrome, i),
            C(i) => (AtlasTextureKind::Polychrome, i),
        };
        AtlasTextureId { kind, index }
    }
}

fn glyph(id: usize, ink: Ink, x: f32, y: f32) -> Glyph {
    let tile = AtlasTile {
        texture_id: ink.texture(),
        tile_id: TileId(id as u32),
        padding: 0,
        bounds: Bounds::new(Default::default(), size(DevicePixels(8), DevicePixels(8))),
    };
    Glyph {
        mask: Rc::new(Texture { tile }),
        x,
        y,
        color: rgba(0x11aa77cc).into(),
    }
}

fn state(clip: Rect) -> State {
    State {
        matrix: Transform::identity(),
        clip,
        alpha: 1.,
        rounded: None,
    }
}

fn payload(y: f32) -> [u8; 44] {
    let mut p = [0; 44];
    for (dst, v) in p[16..]
        .chunks_exact_mut(4)
        .zip([0., y, 1024., 16., 1024., 16., 1.])
    {
        dst.copy_from_slice(&v.to_le_bytes());
    }
    p
}

fn record<'a>(p: &'a [u8], text: &'a Rc<[Glyph]>) -> Record<'a> {
    Record {
        text: Some(text),
        ..Record::leaf(21, p)
    }
}

fn batches(scene: &Scene) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    for b in scene.batches() {
        match b {
            PrimitiveBatch::MonochromeSprites { texture_id, range } => {
                for s in &scene.monochrome_sprites[range] {
                    assert_eq!(s.tile.texture_id, texture_id);
                    out.push((s.tile.tile_id.0 as usize, s.order));
                }
            }
            PrimitiveBatch::PolychromeSprites { texture_id, range } => {
                for s in &scene.polychrome_sprites[range] {
                    assert_eq!(s.tile.texture_id, texture_id);
                    out.push((s.tile.tile_id.0 as usize, s.order));
                }
            }
            _ => unreachable!(),
        }
    }
    out
}

fn verify(scene: &mut Scene, paint: Paint, inks: &[Ink], layout: usize, nesting: usize) -> usize {
    scene.clear();
    let s = state(rect(0., 0., 64., 16.));
    let mut visible = vec![];
    let glyphs: Rc<[Glyph]> = inks
        .iter()
        .enumerate()
        .map(|(i, &ink)| {
            let x = match layout {
                0 => 1.,
                1 => i as f32 * 4.25 - 3.5,
                2 => i as f32 * 8.,
                3 => [-8., 59., 64., 60., 58.][i],
                4 => [0., 32., 2., 34., 4.][i],
                6 => -9.,
                _ => [-6., 0., 2., -2., 3.][i],
            };
            let y: f32 = if layout == 5 {
                [-7., 0., 16., 14., 9.][i]
            } else {
                2.
            };
            visible.push((x.max(0.), y.max(0.), (x + 8.).min(64.), (y + 8.).min(16.)));
            glyph(i + 1, ink, x, y)
        })
        .collect();
    let surround = |scene: &mut Scene, id: usize, page| {
        let shape = Shape {
            bounds: s.clip,
            radii: Default::default(),
            curve: Default::default(),
        };
        s.sprite(scene, glyph(id, C(page), 0., 0.).mask.tile, shape, 0.75);
    };
    surround(scene, 0, 99);
    for _ in 0..nesting {
        scene.push_layer();
    }
    let mut keep = Vec::new();
    paint(s, scene, &record(&payload(0.), &glyphs), &mut keep);
    for _ in 0..nesting {
        scene.pop_layer();
    }
    surround(scene, inks.len() + 1, 0);
    scene.finish();
    let draw = batches(scene);
    let mut pos = vec![None; inks.len() + 2];
    let mut parent = None;
    for (n, &(id, order)) in draw.iter().enumerate() {
        assert!(pos[id].replace(n).is_none());
        if id > 0 && id <= inks.len() && matches!(inks[id - 1], M(_)) {
            assert_eq!(*parent.get_or_insert(order), order);
        }
    }
    assert_eq!(pos[0], Some(0));
    assert_eq!(pos[inks.len() + 1], Some(draw.len() - 1));
    assert_eq!(keep.len(), usize::from(draw.len() > 2));
    if let Some(saved) = keep.first() {
        assert!(Rc::ptr_eq(saved, &glyphs));
    }
    let mut pairs = 0;
    for (i, &(l, t, r, b)) in visible.iter().enumerate() {
        assert_eq!(pos[i + 1].is_some(), l < r && t < b);
        for (j, &(x, y, u, v)) in visible.iter().enumerate().skip(i + 1) {
            if l.max(x) >= r.min(u) || t.max(y) >= b.min(v) {
                continue;
            }
            let forward = match (inks[i], inks[j]) {
                (M(a), M(b)) => a <= b,
                (C(_), M(_)) => false,
                _ => true,
            };
            let actual = pos[i + 1].unwrap() < pos[j + 1].unwrap();
            assert!(
                actual == forward,
                "overlap reversed: {inks:?}, layout={layout}, depth={nesting}, pair=({i},{j}), (id,order)={draw:?}"
            );
            pairs += 1;
        }
    }
    pairs
}

fn checks() {
    let mut scene = Scene::default();
    let mut cases = 0;
    let mut pairs = 0;
    for ink in [
        &[C(1), C(0), C(1)][..],
        &[M(1), C(1), M(0), C(0), C(1)],
        &[C(9), C(0), C(1), M(2), C(0)],
    ] {
        pairs += verify(&mut scene, State::text, ink, 0, 0);
        println!(
            "{ink:?} -> (id, order) {:?} including two surrounding images",
            batches(&scene)
        );
    }
    for mut n in 0..5usize.pow(5) {
        let inks: [Ink; 5] = std::array::from_fn(|_| {
            let k = [M(0), M(1), C(0), C(1), C(2)][n % 5];
            n /= 5;
            k
        });
        for layout in 0..7 {
            for depth in [0, 1, 3] {
                pairs += verify(&mut scene, State::text, &inks, layout, depth);
                cases += 1;
            }
        }
    }
    scene.clear();
    let mut keep = Vec::new();
    scene.push_layer();
    for row in 0..3 {
        let data: Rc<[Glyph]> = [C(2), M(1), C(0), M(0), C(2)]
            .into_iter()
            .enumerate()
            .map(|(i, ink)| glyph(5 * row + i, ink, 0., 0.))
            .collect();
        State::text(
            state(rect(0., 0., 16., 16.)),
            &mut scene,
            &record(&payload(row as f32), &data),
            &mut keep,
        );
    }
    scene.pop_layer();
    scene.finish();
    assert_eq!(
        batches(&scene)
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        [3, 1, 0, 2, 4, 8, 6, 5, 7, 9, 13, 11, 10, 12, 14]
    );
    println!(
        "PASS: 3 directed + {cases} exhaustive scenes; {pairs} overlapping pairs; 3 overlapping sibling records"
    );
}

const ROWS: usize = 24;
const COLS: usize = 64;
struct Work {
    data: Rc<[Glyph]>,
    payloads: Vec<[u8; 44]>,
}

impl Work {
    fn new(case: &str) -> Self {
        let data = (0..COLS)
            .map(|i| {
                let ink = match case {
                    "ordinary" => {
                        if i % 16 == 1 {
                            C(1)
                        } else {
                            M(0)
                        }
                    }
                    "sparse" => match i {
                        1 | 33 | 49 => C(1),
                        17 => C(0),
                        _ => M(0),
                    },
                    "alternating" | "overlap" => C(1 - (i % 2) as u32),
                    _ => unreachable!(),
                };
                glyph(
                    i + 1,
                    ink,
                    i as f32 * if case == "overlap" { 4. } else { 10. },
                    0.,
                )
            })
            .collect();
        Self {
            data,
            payloads: (0..ROWS).map(|i| payload(i as f32 * 12.)).collect(),
        }
    }

    fn draw(&self, paint: Paint, scene: &mut Scene, retained: &mut Vec<Rc<[Glyph]>>) -> usize {
        scene.clear();
        retained.clear();
        let s = state(rect(0., 0., 1024., 512.));
        for p in &self.payloads {
            paint(s, scene, &record(p, &self.data), retained);
        }
        scene.finish();
        black_box(&scene).batches().count()
    }
}

fn bench(case: &str) {
    let work = Work::new(case);
    let mut scenes = [Scene::default(), Scene::default()];
    let mut keeps = [Vec::new(), Vec::new()];
    let mut times = [Vec::new(), Vec::new()];
    let mut counts = [0; 2];
    for i in 0..2 {
        for _ in 0..100 {
            counts[i] = work.draw(MODES[i], &mut scenes[i], &mut keeps[i]);
        }
        assert_eq!(scenes[i].len(), ROWS * COLS);
        assert_eq!(keeps[i].len(), ROWS);
    }
    let frames = 300;
    for _ in 0..6 {
        for i in [0, 1, 1, 0] {
            let start = Instant::now();
            for _ in 0..frames {
                black_box(work.draw(MODES[i], &mut scenes[i], &mut keeps[i]));
            }
            times[i].push(start.elapsed().as_nanos() as u64 / frames);
        }
    }
    let medians = times.each_ref().map(|t| {
        let mut v = t.clone();
        v.sort_unstable();
        (v[5] + v[6]) as f64 / 2000.
    });
    println!(
        "{case}: batches {counts:?}, median us/frame {medians:?}, delta {:+.1}%, samples ns/frame {times:?}",
        (medians[1] / medians[0] - 1.) * 100.
    );
}

fn memory(case: &str, mode: &str) {
    let work = Work::new(case);
    let mut scenes: Vec<_> = (0..128).map(|_| (Scene::default(), Vec::new())).collect();
    let pause = || {
        println!("ready");
        std::io::stdout().flush().unwrap();
        std::io::stdin().read_line(&mut String::new()).unwrap();
    };
    pause();
    for _ in 0..3 {
        for (scene, keep) in &mut scenes {
            black_box(work.draw(MODES[usize::from(mode == "candidate")], scene, keep));
        }
    }
    pause();
    black_box(scenes);
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    match args[1].as_str() {
        "negative" => {
            verify(
                &mut Scene::default(),
                State::before,
                &[C(1), C(0), C(1)],
                0,
                0,
            );
        }
        "check" => checks(),
        "bench" => {
            for case in ["ordinary", "sparse", "alternating", "overlap"] {
                bench(case);
            }
        }
        "memory" => memory(&args[2], &args[3]),
        _ => unreachable!(),
    }
}
