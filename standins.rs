#![allow(unused,non_snake_case,unexpected_cfgs)]
extern crate self as anyhow;
extern crate self as gpui;
extern crate self as gpui_renderer_metal;
extern crate self as tiny_skia;
use std::{borrow::Cow, cell::{Cell, RefCell}, collections::HashMap, rc::Rc, sync::Arc};
pub type Result<T> = std::result::Result<T,&'static str>;
#[macro_export]
macro_rules! bail { ($msg:literal $(,$rest:expr)*) => {return Err($msg)} }
#[macro_export]
macro_rules! ensure { ($ok:expr, $msg:literal $(,$rest:expr)*) => {if !($ok) {bail!($msg)}} }
pub trait Context<T> { fn context(self, why:&'static str)->Result<T>; }
impl<T> Context<T> for Option<T> { fn context(self,why:&'static str)->Result<T> {self.ok_or(why)} }

#[derive(Clone,Copy,Default,Debug,PartialEq,Eq)]
pub struct DevicePixels(pub i32);
#[derive(Clone,Copy,Default,Debug,PartialEq)]
pub struct ScaledPixels(pub f32);
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq)]
pub struct Size<T>{ pub width:T, pub height:T }
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq)]
pub struct Point<T>{ pub x:T,pub y:T }
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq)]
pub struct Bounds<T>{ pub origin:Point<T>,pub size:Size<T> }
pub fn size<T>(width:T,height:T)->Size<T> {Size{width,height}}
pub fn point<T>(x:T,y:T)->Point<T> {Point{x,y}}
impl<T> Bounds<T>{ fn new(origin:Point<T>,size:Size<T>)->Self {Self{origin,size}} }
impl Bounds<DevicePixels> {
    fn union(&self,b:&Self)->Self {
        let x = self.origin.x.0.min(b.origin.x.0);
        let y = self.origin.y.0.min(b.origin.y.0);
        let r = (self.origin.x.0+self.size.width.0).max(b.origin.x.0+b.size.width.0);
        let d = (self.origin.y.0+self.size.height.0).max(b.origin.y.0+b.size.height.0);
        Self::new(point(DevicePixels(x),DevicePixels(y)),size(DevicePixels(r-x),DevicePixels(d-y)))
    }
}
impl Bounds<ScaledPixels> {
    fn is_empty(&self)->bool {self.size.width.0<=0. || self.size.height.0<=0.}
    fn intersects(&self,b:&Self)->bool {!self.intersect(b).is_empty()}
    fn left(&self)->ScaledPixels {self.origin.x}
    fn top(&self)->ScaledPixels {self.origin.y}
    fn intersect(&self,b:&Self)->Self {
        let x = self.origin.x.0.max(b.origin.x.0);
        let y = self.origin.y.0.max(b.origin.y.0);
        let r = (self.origin.x.0+self.size.width.0).min(b.origin.x.0+b.size.width.0);
        let d = (self.origin.y.0+self.size.height.0).min(b.origin.y.0+b.size.height.0);
        Self::new(point(ScaledPixels(x),ScaledPixels(y)),size(ScaledPixels(r-x),ScaledPixels(d-y)))
    }
}
#[derive(Clone,Copy,Default,Debug,PartialEq)]
pub struct Corners<T>{top_left:T,top_right:T,bottom_left:T,bottom_right:T}
impl Corners<ScaledPixels>{fn clamp_radii_for_quad_size(self,_:Size<ScaledPixels>)->Self {self}}
#[derive(Clone,Copy,Default,Debug,PartialEq)]
pub enum CornerCurve { #[default] Circular, Continuous }
#[derive(Clone,Copy,Default,Debug,PartialEq)]
pub struct ContentMask<T>{bounds: Bounds<T>}
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Transform{sx:f32,sy:f32,kx:f32,ky:f32,tx:f32,ty:f32}
impl Transform {
    fn from_scale(sx:f32,sy:f32)->Self {Self::from_row(sx,0.,0.,sy,0.,0.)}
    fn from_row(sx:f32,ky:f32,kx:f32,sy:f32,tx:f32,ty:f32)->Self {Self{sx,ky,kx,sy,tx,ty}}
    fn pre_concat(self,_:Self)->Self {unreachable!()}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub enum AtlasTextureKind{Monochrome,Polychrome}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct AtlasTextureId{index:u32,kind:AtlasTextureKind}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct AtlasTile{texture_id:AtlasTextureId,bounds:Bounds<DevicePixels>}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct GlyphId(pub u32);
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct FontId(pub usize);
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub struct ImageId(pub usize);
#[derive(Clone,Copy)]
pub struct Pixels;
impl Pixels{pub const ZERO:Pixels=Pixels;}
#[derive(Clone,Copy)]
pub struct RenderImageParams{image_id:ImageId,frame_index:usize}
#[derive(Clone,Copy)]
pub struct RenderGlyphParams{font_id:FontId,glyph_id:GlyphId,font_size:Pixels,subpixel_variant:(),scale_factor:f32,is_emoji:bool,subpixel_rendering:bool,dilation:u32}
#[derive(Clone,Copy)]
pub enum AtlasKey{Image(RenderImageParams),Glyph(RenderGlyphParams)}
impl AtlasKey{
    fn slot(&self)->(AtlasTextureKind,u64){
        match self {
            AtlasKey::Image(k)=>(AtlasTextureKind::Polychrome,k.image_id.0 as u64),
            AtlasKey::Glyph(k)=>(AtlasTextureKind::Monochrome,(k.font_id.0 as u64)<<32 | k.glyph_id.0 as u64)
        }
    }
}
pub trait PlatformAtlas {
    fn get_or_insert_with<'a>(&self,key:AtlasKey,build:&mut dyn FnMut()->Result<Option<(Size<DevicePixels>,Cow<'a,[u8]>)>>)->Result<Option<AtlasTile>>;
    fn remove(&self,key:&AtlasKey);
    fn texture_bytes(&self,id:AtlasTextureId)->usize;
}
#[derive(Default)]
struct Atlas {
    keys:RefCell<HashMap<(AtlasTextureKind,u64),AtlasTile>>,
    storage:RefCell<HashMap<AtlasTextureId,(usize,Box<[u8]>)>>,
    freed:RefCell<Vec<AtlasTextureId>>,
    live:Cell<usize>,
    peak:Cell<usize>,
    uploads:Cell<u32>,
    removed:Cell<u32>,
}
impl PlatformAtlas for Atlas {
    fn get_or_insert_with<'a>(&self,key:AtlasKey,build:&mut dyn FnMut()->Result<Option<(Size<DevicePixels>,Cow<'a,[u8]>)>>)->Result<Option<AtlasTile>> {
        let slot=key.slot();
        if let Some(tile)=self.keys.borrow().get(&slot) {return Ok(Some(*tile))}
        let (s,pixels)=build()?.unwrap();
        let index=self.uploads.get()+1;
        self.uploads.set(index);
        let mut freed=self.freed.borrow_mut();
        let texture_id=match freed.iter().rposition(|id|id.kind==slot.0){
            Some(i)=>freed.remove(i),
            None=>AtlasTextureId{index,kind:slot.0},
        };
        let tile=AtlasTile{texture_id,bounds:Bounds::new(Default::default(),s)};
        let channels=if slot.0==AtlasTextureKind::Polychrome{4}else{1};
        assert_eq!(pixels.len(),s.width.0 as usize*s.height.0 as usize*channels);
        let copy=std::hint::black_box(pixels.into_owned().into_boxed_slice());
        let live=self.live.get()+copy.len();
        self.live.set(live);
        self.peak.set(self.peak.get().max(live));
        self.keys.borrow_mut().insert(slot,tile);
        self.storage.borrow_mut().insert(texture_id,(s.width.0 as usize,copy));
        Ok(Some(tile))
    }
    fn remove(&self,key:&AtlasKey){
        let tile=self.keys.borrow_mut().remove(&key.slot()).unwrap();
        let (_,bytes)=self.storage.borrow_mut().remove(&tile.texture_id).unwrap();
        self.freed.borrow_mut().push(tile.texture_id);
        self.live.set(self.live.get()-bytes.len());
        self.removed.set(self.removed.get()+1);
    }
    fn texture_bytes(&self,id:AtlasTextureId)->usize{self.storage.borrow().get(&id).map_or(0,|r|r.1.len())}
}
#[derive(Copy,Clone)]
pub struct Hsla{rgba:u32,a:f32}
pub fn rgba(v:u32)->Hsla {Hsla{rgba:v,a:(v&255) as f32/255.}}
impl Hsla {fn opacity(mut self,x:f32)->Self{self.a*=x;self}}
pub enum SpriteAnimationId { NONE }
pub struct PolychromeSprite {order:u32,corner_curve:CornerCurve,pad:u32,tile:AtlasTile,grayscale:bool,opacity:f32,bounds:Bounds<ScaledPixels>,content_mask:ContentMask<ScaledPixels>,corner_radii:Corners<ScaledPixels>}
impl PolychromeSprite {fn with_premultiplied_alpha(self)->Self{self}}
pub struct MonochromeSprite {order:u32,animation:SpriteAnimationId,tile:AtlasTile,bounds:Bounds<ScaledPixels>,content_mask:ContentMask<ScaledPixels>,color:Hsla,transformation:()}
struct Sprite {tile:AtlasTile,bounds:Bounds<ScaledPixels>,tint:Option<u32>}
impl From<PolychromeSprite> for Sprite{fn from(v:PolychromeSprite)->Self{Self{tile:v.tile,bounds:v.bounds,tint:None}}}
impl From<MonochromeSprite> for Sprite{fn from(v:MonochromeSprite)->Self{Self{tile:v.tile,bounds:v.bounds,tint:Some(v.color.rgba)}}}
#[derive(Default)]
pub struct Scene {sprites:Vec<Sprite>,polychrome_sprites:Vec<AtlasTile>,layers:Vec<u32>,order:u32,staged:Vec<(u32,Sprite)>}
impl Scene {
    fn clear(&mut self){self.sprites.clear();self.polychrome_sprites.clear();self.order=0;}
    fn finish(&mut self){assert!(self.layers.is_empty() && self.staged.is_empty())}
    // For overlapping test sprites only: parent before child, then kind and page within a layer.
    fn push_layer(&mut self){self.order+=1;self.layers.push(self.order);}
    fn pop_layer(&mut self){
        self.layers.pop().unwrap();
        if self.layers.is_empty(){
            self.staged.sort_by_key(|(order,s)|(*order,s.tint.is_none(),s.tile.texture_id.index));
            self.sprites.extend(self.staged.drain(..).map(|(_,s)|s));
        }
    }
    fn insert_primitive(&mut self,p:impl Into<Sprite>){
        let sprite=p.into();
        if sprite.tint.is_none(){self.polychrome_sprites.push(sprite.tile);}
        if let Some(&layer)=self.layers.last(){self.staged.push((layer,sprite));}else{self.sprites.push(sprite);}
    }
}
struct Command;
impl Command{fn waitUntilCompleted(self){}}
struct LayerStub;
impl LayerStub{fn maximumDrawableCount(&self)->u32{2} fn setMaximumDrawableCount(&self,_:u32){}}
struct Readback(Vec<u8>);
impl Readback{fn into_bytes(self)->Vec<u8>{self.0}}
#[derive(Default)]
pub struct MetalRenderer {atlas:Rc<Atlas>,output:Vec<u8>}
impl MetalRenderer {
    fn new_headless(_:())->Result<Self>{Ok(Self::default())}
    fn sprite_atlas(&self)->&Rc<Atlas>{&self.atlas}
    fn update_transparency(&self,_:bool){}
    fn update_drawable_size(&self,_:Size<DevicePixels>){}
    fn layer(&self)->Option<&LayerStub>{None}
    fn new_scene_texture(&self,_:Size<DevicePixels>)->Result<usize>{unreachable!()}
    fn read_headless_image(&self)->Result<Readback>{Ok(Readback(self.output.clone()))}
    fn render_scene_damaged(&mut self,scene:&Scene,viewport:Size<DevicePixels>,_:Option<Bounds<DevicePixels>>)->Result<Command>{
        let (w,h)=(viewport.width.0 as usize,viewport.height.0 as usize);
        self.output=vec![0;w*h*4];
        let textures=self.atlas.storage.borrow();
        for sprite in &scene.sprites {
            let (stride,src)=&textures[&sprite.tile.texture_id];
            let a=sprite.bounds;
            let b=sprite.tile.bounds;
            for y in a.origin.y.0 as usize..h.min((a.origin.y.0+a.size.height.0) as usize) {
                for x in a.origin.x.0 as usize..w.min((a.origin.x.0+a.size.width.0) as usize) {
                    let sy=b.origin.y.0 as usize+((y as f32+0.5-a.origin.y.0)/a.size.height.0*b.size.height.0 as f32) as usize;
                    let sx=b.origin.x.0 as usize+((x as f32+0.5-a.origin.x.0)/a.size.width.0*b.size.width.0 as f32) as usize;
                    let p=sy*stride+sx;
                    let bgra=match sprite.tint {
                        Some(c)=>{let [r,g,b,_]=c.to_be_bytes();[b,g,r,src[p]]},
                        None=>{let [b,g,r,a]:[u8;4]=src[4*p..4*p+4].try_into().unwrap();
                            let straight=|c:u8| ((c as u32*255)/a.max(1) as u32).min(255) as u8;
                            [straight(b),straight(g),straight(r),a]}
                    };
                    self.output[(y*w+x)*4..(y*w+x+1)*4].copy_from_slice(&bgra);
                }
            }
        }
        Ok(Command)
    }
}
struct Shown;
#[derive(Default)]
struct Meter;
enum Track {Parse,Paint}
impl Meter{fn since(&self,_:Track,_:std::time::Instant){}}
