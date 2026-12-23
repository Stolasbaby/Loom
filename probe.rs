fn image(l:&mut List,id:u32,generation:u32,x:f32,y:f32,w:f32,h:f32){
    l.push(5,&[id,0,generation,0,F(x),F(y),F(w),F(h),0,0,0,0,0,0,F(1.),F(1.),F(1.)]);
}

fn batch(s:&mut Surface,count:u32,generation:u32,draw:bool,replace:u32) {
    let (w,h)=(2048u32,1536u32);
    let mut wire=Vec::<Vec<u8>>::new();
    let mut list=List::new();
    list.0[16..20].copy_from_slice(&generation.to_le_bytes());
    for i in 0..replace {
        let id=i+1;
        let len=(w*h*4) as usize;
        let start=list.0.len();
        list.push(13,&[id,0,generation,0,w,h,w*4]);
        list.0[start+4..start+8].copy_from_slice(&(36+len as u32).to_le_bytes());
        wire.push(std::mem::take(&mut list.0));
        let mut pixels=vec![(generation*8+id) as u8;len];
        for p in pixels.chunks_exact_mut(4) {p[3]=255;}
        wire.push(pixels);
    }
    for i in 0..count {
        if i<replace {
            image(&mut list,i+1,generation,(i%2*1024) as f32,(i/2*768) as f32,1024.,768.);
        }else{
            list.push(frame::KEEP,&[generation-1,0,i,1]);
        }
    }
    wire.push(list.finish());
    let parts:Vec<_>=wire.iter().map(Vec::as_slice).collect();
    if draw {
        s.prepare(&parts).unwrap();
        assert_eq!(s.scene.sprites.len(),count as usize);
        let storage=s.renderer.atlas.storage.borrow();
        for (i,sprite) in s.scene.sprites.iter().enumerate(){
            let (_,pixels)=&storage[&sprite.tile.texture_id];
            let expected_gen=if i<replace as usize {generation}else{1};
            let expected=(expected_gen*8+1+i as u32) as u8;
            assert_eq!(pixels[0],expected);
            assert_eq!(pixels[pixels.len()-4],expected);
        }
        s.pending=Damage::None;
    }else{
        s.stage(&parts).unwrap();
    }
    assert_eq!(s.resources.atlas_bytes(&s.renderer),count as usize*(w*h*4) as usize);
}

pub(super) fn run(){
    let mut args=std::env::args().skip(1);
    let scenario=args.next().unwrap();
    let count:u32=args.next().unwrap().parse().unwrap();
    if scenario=="refused" { return refused(count); }
    let mut s=surface(2048,1536);
    let atlas=s.renderer.sprite_atlas().clone();
    let mut live=vec![];
    batch(&mut s,count,1,true,count);
    live.push(atlas.live.get());
    match scenario.as_str() {
        "queued"|"drawn"|"mixed"=>{
            let changed=if scenario=="mixed"{count/2}else{count};
            batch(&mut s,count,2,scenario=="drawn",changed);
            live.push(atlas.live.get());
            batch(&mut s,count,3,true,changed);
        },
        "release"=>{
            s.stage(&[&List::new().finish()]).unwrap();
            live.push(atlas.live.get());
            let mut release=List::new();
            for id in 1..=count {release.push(14,&[id,0,1,0]);}
            s.stage(&[&release.finish()]).unwrap();
            assert!(s.resources.images.is_empty());
            live.push(atlas.live.get());
            batch(&mut s,count,4,true,count);
        },
        _=>unreachable!()
    }
    live.push(atlas.live.get());
    let (uploads,input)=s.resources.uploaded();
    assert_eq!(uploads,atlas.uploads.get() as usize);
    assert_eq!(input,uploads*2048*1536*4);
    assert_eq!(atlas.live.get(),count as usize*2048*1536*4);
    assert_eq!(atlas.removed.get()+count,atlas.uploads.get());
    let high=atlas.peak.get();
    drop(s);
    assert_eq!(atlas.live.get(),0);
    assert_eq!(atlas.removed.get(),atlas.uploads.get());
    println!("{{\"live\":{:?},\"peak\":{},\"uploads\":{},\"input\":{},\"removed\":{}}}",live,high,uploads,input,atlas.removed.get());
    std::io::stdin().read_line(&mut String::new()).unwrap();
}

#[test]
fn kept_ranges_own_their_images_and_preserve_glyph_lifetimes(){
    for subset in 0..64 {
        let mut s=surface(48,8);
        let atlas=s.renderer.sprite_atlas().clone();
        let mut first=List::new();
        for i in 0..6 {
            let id=i+1;
            if i%2==0 {
                let mut upload=vec![id,0,1,0,640,4,640*4];
                upload.resize(7+640*4,0xff000000 | id*0x00010101);
                first.push(13,&upload);
                image(&mut first,id,1,(i*8) as f32,0.,4.,4.);
            }else{
                first.push(17,&[id,0,1,0,4,4,WHITE,WHITE,WHITE,WHITE]);
                first.push(19,&[id,0,1,0,1,id,0,0,0,RED]);
                first.push(21,&[id,0,1,0,F((i*8) as f32),0,F(4.),F(4.),F(4.),F(4.),F(1.)]);
            }
        }
        let original=s.read(&first.finish()).unwrap();
        let old:Vec<_>=s.list.items.iter().map(|i|{
            Rc::downgrade(i.image.as_ref().unwrap_or_else(||&i.text.as_ref().unwrap()[0].mask))
        }).collect();
        let mut delta=List::new();
        let mut kept=0;
        let mut expected=0;
        for i in 0..6 {
            let id=i+1;
            if i%2==0 {delta.push(14,&[id,0,1,0]);}else{delta.push(20,&[id,0,1,0]);delta.push(18,&[id,0,1,0]);}
            if subset & (1<<i)!=0 {
                delta.push(frame::KEEP,&[1,0,i,1]);
                kept+=1;
                expected+=if i%2==0{640*4*4}else{16};
            }
        }
        s.stage(&[&delta.finish()]).unwrap();
        for (i,value) in old.iter().enumerate(){
            assert_eq!(value.upgrade().is_some(),i%2==1 || subset&(1<<i)!=0,"subset={subset},item={i}");
        }
        let glyphs_kept=(subset&0b101010i32).count_ones() as usize;
        assert_eq!(atlas.live.get(),expected+(3-glyphs_kept)*16);
        let mut again=List::new();
        if kept>0 {again.push(frame::KEEP,&[1,0,0,kept]);}
        s.resize(48,8,1.).unwrap();
        let pixels=s.read(&again.finish()).unwrap();
        assert_eq!(atlas.live.get(),expected);
        for x in 0..48 {
            let part=&pixels[x*4..x*4+4];
            if subset & (1<<(x/8))!=0 {assert_eq!(part,&original[x*4..x*4+4]);}else{assert_eq!(part,&[0;4]);}
        }
        assert_eq!(atlas.uploads.get(),6);
        s.stage(&[&List::new().finish()]).unwrap();
        assert_eq!(atlas.live.get(),glyphs_kept*16);
        s.resize(48,8,1.).unwrap();
        s.read(&List::new().finish()).unwrap();
        assert_eq!(atlas.live.get(),0);
    }
}

#[test]
fn a_pending_scene_keeps_its_tiles_across_rejection_release_and_retry(){
    let mut s=surface(32,32);
    let mut first=List::new();
    first.upload(1);
    first.image(1,0.,0.);
    s.prepare(&[&first.finish()]).unwrap();
    let tex=Rc::downgrade(&s.resources.images[&1].1);
    let mut rejected=List::new();
    rejected.upload(2);
    rejected.push(8,&[]);
    assert!(s.stage(&[&rejected.finish()]).is_err());
    let mut retry=List::new();
    retry.push(14,&[1,0,1,0]);
    retry.push(frame::KEEP,&[1,0,0,1]);
    let frame=retry.finish();
    s.stage(&[&frame]).unwrap();
    assert!(s.resources.images.is_empty());
    assert!(s.painted && s.pending==Damage::Full && tex.upgrade().is_some());
    let p=s.read(&frame).unwrap();
    check(&p,32,8,8,[0,255,0,128]);
    assert_eq!(s.read(&frame).unwrap(),p);
}

pub(super) fn refused(op:u32){
    let mut s=surface(32,32);
    let atlas=s.renderer.sprite_atlas().clone();
    let mut original=List::new();
    original.upload(1);
    original.image(1,0.,0.);
    let original=original.finish();
    let drawn=s.read(&original).unwrap();
    let before=atlas.live.get();
    let mut bad=List::new();
    let (w,h)=(2048u32,1536u32);
    let len=w*h*4;
    let at=bad.0.len();
    bad.push(13,&[1,0,2,0,w,h,w*4]);
    bad.0[at+4..at+8].copy_from_slice(&(36+len).to_le_bytes());
    let header=std::mem::take(&mut bad.0);
    let pixels=vec![255;len as usize];
    bad.image(2,0.,0.);
    bad.push(op,&[]);
    assert!(s.stage(&[&header,&pixels,&bad.finish()]).is_err());
    let leftover=atlas.live.get()-before;
    assert_eq!(s.resources.images[&1].0,1);
    s.resize(32,32,1.).unwrap();
    assert_eq!(s.read(&original).unwrap(),drawn);
    drop(s);
    assert_eq!(atlas.live.get(),0);
    println!("{{\"leftover\":{}}}",leftover);
    std::io::stdin().read_line(&mut String::new()).unwrap();
}
