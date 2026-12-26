use super::*;
use std::fs;
use violet::{Canvas,faceplate::{look, themes::THEMES}};

struct Temp(PathBuf);
impl Temp {
    fn new()->Self {
        use std::sync::atomic::{AtomicUsize,Ordering};
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        let n=NEXT.fetch_add(1,Ordering::Relaxed);
        let dir=std::env::temp_dir().join(format!("chopper-ui-{}-{n}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn app(&self)->App {App::new(&self.0.join("kit.chp"))}
}
impl Drop for Temp {
    fn drop(&mut self) {let _=fs::remove_dir_all(&self.0);}
}

fn synthetic()->Kit {Kit::new(kit::impulses(RATE*3)).unwrap()}
fn event(kind:u16,code:u16,x:i32,y:i32)->Event {
    Event {kind,code,x:x*2,y:y*2,value:0,t_us:0}
}
fn tap(a:&mut App,x:i32,y:i32) {
    a.touch(event(TOUCH_DOWN,0,x,y));
    a.touch(event(TOUCH_UP,0,x,y));
}
fn finish_job(a:&mut App) {
    for _ in 0..300 {
        a.poll();
        if a.job.is_none(){return;}
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("storage worker stalled");
}

#[test]
fn explicit_record_stop_and_focus_loss_preserve_prior_kit() {
    let dir=Temp::new();
    let mut a=dir.app();
    assert!(a.capture.is_none());
    // The test build never starts the mic or audio workers.
    tap(&mut a,180,565);
    assert!(a.capture.is_some());
    a.capture=Some(capture::mock_recording());
    tap(&mut a,180,565);
    assert!(a.capture.as_ref().unwrap().stopping());
    a.blur();
    a.install(synthetic(),true);
    tap(&mut a,85,102);
    assert_eq!(a.armed,Some(Action::Record));
    assert!(a.capture.is_none());
    tap(&mut a,85,102);
    assert!(a.capture.is_some());
    a.blur();
    assert_eq!(a.kit,Some(synthetic()));
    assert!(a.capture.is_none() && !a.file.exists());
}

#[test]
fn touch_slots_and_edit_controls_address_each_pad_independently() {
    let dir=Temp::new();
    let mut a=dir.app();
    a.install(synthetic(),true);
    for i in 0..PADS {
        let (x,y)=(50+(i%4) as i32*85,400+(i/4) as i32*113);
        assert_eq!(view::hit(&a,2*x,2*y),Some(Action::Hit(i)));
    }
    a.touch(event(TOUCH_DOWN,0,50,400));
    a.touch(event(MT_DOWN,4,50,400));
    a.touch(event(MT_DOWN,11,140,400));
    assert_eq!((a.slots[4],a.slots[11],a.pad),(Some(0),Some(1),1));
    a.touch(event(TOUCH_UP,0,50,400));
    assert_eq!(a.pad,1);
    a.touch(event(MT_UP,11,140,400));
    a.touch(event(MT_UP,4,50,400));
    tap(&mut a,220,310);
    assert!(a.edit);
    let before=a.selected();
    tap(&mut a,225,405);
    assert_eq!(a.selected().start,before.start+16);
    tap(&mut a,300,464);
    assert_eq!(a.zoom,1);
    let window=a.window();
    a.touch(event(TOUCH_DOWN,0,80,224));
    a.touch(event(TOUCH_MOVE,0,150,224));
    assert_eq!(a.window(),window);
    a.blur();
    assert_eq!(a.selected().start,before.start+16);
    tap(&mut a,262,351);
    tap(&mut a,72,409);
    assert_eq!(a.selected().end,before.end-16);
    for _ in 0..15 {tap(&mut a,310,517);}
    assert_eq!(a.selected().pitch,12);
    tap(&mut a,80,585);
    tap(&mut a,261,585);
    assert!(a.selected().reverse && a.selected().group==1);
    assert_eq!(a.kit.as_ref().unwrap().pads[0],synthetic().pads[0]);
}

#[test]
fn explicit_save_and_replace_confirmations_keep_audio_local() {
    let dir=Temp::new();
    let mut a=dir.app();
    a.install(synthetic(),true);
    assert!(!a.file.exists());
    tap(&mut a,302,106);
    finish_job(&mut a);
    assert!(!a.dirty && a.file.exists());
    a.activate(Action::Reverse);
    tap(&mut a,302,106);
    finish_job(&mut a);
    assert!(a.dirty && a.armed==Some(Action::Save));
    assert_eq!(Kit::load(&a.file).unwrap(),synthetic());
    tap(&mut a,302,106);
    finish_job(&mut a);
    let mut fresh=dir.app();
    tap(&mut fresh,180,643);
    tap(&mut fresh,180,414);
    finish_job(&mut fresh);
    assert_eq!(fresh.kit,a.kit);
    tap(&mut fresh,180,110);
    tap(&mut fresh,180,470);
    assert!(a.file.exists());
    tap(&mut fresh,180,470);
    finish_job(&mut fresh);
    assert!(!a.file.exists() && fresh.kit.is_some());
}
fn save_render(c: &Canvas, name: &str) {
    let Some(dir) = std::env::var_os("CHOPPER_RENDER") else { return };
    let mut bytes = vec![0u8; 54];
    bytes[..2].copy_from_slice(b"BM");
    for (offset, n) in [(2,54+720*1600*3u32),(10,54),(14,40),(18,720),(22,1600)] {
        bytes[offset..offset+4].copy_from_slice(&n.to_le_bytes());
    }
    bytes[26] = 1;
    bytes[28] = 24;
    for row in c.px.chunks_exact(720).rev() {
        for p in row { bytes.extend_from_slice(&p.to_le_bytes()[..3]); }
    }
    fs::write(Path::new(&dir).join(format!("{name}.bmp")),bytes).unwrap();
}

#[test]
fn sdk_renders_synthetic_waveforms_in_both_appearances() {
    let dir=Temp::new();
    let mut a=dir.app();
    let f=fp::Typography::load();
    let mut c=Canvas::new(720,1600);
    let ivory=look::elfenbein();
    let theme=&THEMES[ivory.theme.unwrap()];
    let (g,b,_)=look::colours(theme,false,false,ivory.ground,ivory.boxes);
    let night=look::night();
    let (dg,db,_)=look::colours(theme,true,false,night.ground,night.boxes);
    let mut render=|a:&App,name:&str,dark:bool| {
        let (g,b)=if dark{(&dg,&db)}else{(&g,&b)};
        view::draw(a,&mut c,&f,g,b);
        assert!(c.px.contains(&b.strong));
        save_render(&c,name);
    };
    render(&a,"welcome",false);
    a.capture=Some(capture::mock_recording());
    render(&a,"capture",false);
    a.capture=None;
    a.install(synthetic(),true);
    a.pad=6;
    a.activate(Action::Reverse);
    a.activate(Action::Group);
    for _ in 0..3 {a.activate(Action::Pitch(-1));}
    render(&a,"pads",false);
    a.activate(Action::Edit);
    a.zoom=2;
    render(&a,"editor",true);
}

#[test]
fn guide_does_not_record_change_a_draft_or_cover_the_microphone() {
    let dir = Temp::new();
    let mut a = dir.app();
    tap(&mut a,334,50);
    assert!(a.guide.open());
    tap(&mut a,180,565);
    tap(&mut a,28,60);
    assert!(!a.guide.open() && a.capture.is_none());
    a.install(synthetic(),true);
    tap(&mut a,220,310);
    tap(&mut a,334,50);
    assert!(a.guide.open());
    tap(&mut a,310,516);
    tap(&mut a,28,60);
    assert!(a.edit && a.dirty && !a.guide.open());
    assert_eq!(a.kit, Some(synthetic()));
    a.capture = Some(capture::mock_recording());
    tap(&mut a,334,50);
    assert!(!a.guide.open());
    assert!(a.capture.as_ref().unwrap().live());
    a.blur();
}
