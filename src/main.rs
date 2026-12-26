mod capture;
mod kit;
mod mixer;
mod view;
mod help;

pub const SUBTITLE: &str = "Turn recordings into playable samples";
pub const GUIDE: &[(&str, &str)] = &[
    ("Make your first kit", "Tap Record and allow the microphone. Clap, pause, then tap a table. Tap Stop and slice within six seconds or let recording stop automatically."),
    ("Play the pads", "Each pad plays a piece of your recording. Tap two together to layer sounds. Stop all silences the pads."),
    ("Trim a slice", "Tap a pad and choose Edit pad. Select In or Out and drag the waveform. Zoom for precision and tap Audition to listen."),
    ("Change the sound", "Raise Pitch to play faster and higher. Reverse plays the slice backwards. Done returns to the pads."),
    ("Keep sounds apart", "Give two pads the same choke group. Starting either pad fades the other out."),
    ("Keep your work", "Save kit stores one kit on this device. Open it from Saved kit. Unsaved edits disappear when you quit."),
];

use kit::{Kit, Pad, RATE, PADS, GROUPS};
use std::{io, path::{Path, PathBuf}, sync::mpsc::{self,Receiver,TryRecvError,RecvTimeoutError},
          time::{Duration,Instant}};
use violet::{faceplate as fp,device::*};

const FILE:&str="/data/chopper/kit.chp";
const ZOOM:[usize;6]=[1,2,4,8,16,32];

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action {
    Record, Cancel, Stop, Saved, Back, Save, Open, Delete,
    Hit(usize), Edit, Test, Previous, Next, Wave, Edge(bool),
    Zoom(i8), Nudge(i8), Pitch(i8), Reverse, Group, Silence,
}

enum Job {
    Read(Kit), Saved, Deleted, Existing, Failed(&'static str),
}

struct Drag {
    start:bool,
    window:(usize,usize),
    before:Pad,
    dirty:bool,
}

struct App {
    guide: help::Guide,
    file:PathBuf,
    kit:Option<Kit>,
    dirty:bool,
    capture:Option<capture::Capture>,
    job:Option<Receiver<Job>>,
    output:mixer::Output,
    saved:bool,
    edit:bool,
    pad:usize,
    start:bool,
    zoom:usize,
    drag:Option<Drag>,
    down:Option<Action>,
    armed:Option<Action>,
    primary:Option<usize>,
    slots:[Option<usize>;16],
    active:usize,
    failed:bool,
    note:&'static str,
}

impl App {
    fn new(path:&Path) -> Self {
        Self {guide:help::Guide::default(),file:path.to_owned(),kit:None,dirty:false,capture:None,job:None,
            output:mixer::Output::new(),saved:false,edit:false,pad:0,start:true,zoom:0,
            drag:None,down:None,armed:None,primary:None,slots:[None;16],active:0,failed:false,note:""}
    }

    fn clear_touches(&mut self) {
        self.down=None;
        self.primary=None;
        self.slots.fill(None);
        self.armed=None;
    }

    fn blur(&mut self) {
        self.guide.cancel_touch();
        if self.capture.take().is_some() {self.note="Recording canceled.";}
        if let (Some(drag),Some(kit))=(self.drag.take(),self.kit.as_mut()) {
            kit.pads[self.pad]=drag.before;
            self.dirty=drag.dirty;
        }
        self.clear_touches();
        self.output.stop();
    }

    fn install(&mut self,kit:Kit,new:bool) {
        self.output.stop();
        self.clear_touches();
        self.kit=Some(kit);
        self.dirty=new;
        self.saved=false;
        self.edit=false;
        self.pad=0;
        self.zoom=0;
        self.start=true;
        self.note=if new {"Tap a pad to play its slice."}else{"Saved kit loaded."};
    }

    fn disk(&mut self,key:Action,replace:bool) {
        let file=self.file.clone();
        let source=self.kit.clone();
        let (tx,rx)=mpsc::channel();
        self.job=Some(rx);
        let _=std::thread::Builder::new().name("kit-file".into()).spawn(move|| {
            let result=match key {
                Action::Open=>match Kit::load(&file) {
                    Ok(kit)=>Job::Read(kit),
                    Err(e) if e.kind()==io::ErrorKind::NotFound=>Job::Failed("No saved kit yet."),
                    Err(_)=>Job::Failed("Couldn’t open the saved kit."),
                },
                Action::Save if !replace && file.try_exists().unwrap_or(true)=>Job::Existing,
                Action::Save=>match source {
                    Some(kit) if kit.save(&file).is_ok()=>Job::Saved,
                    _=>Job::Failed("Save failed. Draft kept."),
                },
                Action::Delete=>match std::fs::remove_file(file) {
                    Ok(())=>Job::Deleted,
                    Err(e) if e.kind()==io::ErrorKind::NotFound=>Job::Failed("No saved kit yet."),
                    Err(_)=>Job::Failed("Couldn’t remove the saved kit."),
                },
                _=>return,
            };
            let _=tx.send(result);
        });
    }

    fn poll(&mut self) -> bool {
        if let Some(c)=&self.capture {
            if let Some(take)=c.poll() {
                self.capture=None;
                match take {
                    Ok(kit)=>self.install(kit,true),
                    Err(msg)=>self.note=msg,
                }
            }
            return true;
        }
        if let Some(rx)=&self.job {
            let result=match rx.try_recv() {
                Err(TryRecvError::Empty)=>return false,
                Err(TryRecvError::Disconnected)=>Job::Failed("Storage unavailable."),
                Ok(result)=>result,
            };
            self.job=None;
            match result {
                Job::Read(kit)=>self.install(kit,false),
                Job::Saved=>{self.dirty=false; self.saved=false; self.note="Kit saved on this device.";}
                Job::Existing=>{self.armed=Some(Action::Save);self.note="Tap Replace to overwrite the saved kit.";}
                Job::Deleted=>{self.dirty=self.kit.is_some(); self.note="Saved kit removed.";}
                Job::Failed(msg)=>self.note=msg,
            }
            return true;
        }
        let active=self.output.active();
        let failed=self.output.failed();
        let changed=active!=self.active || failed!=self.failed;
        self.active=active;
        self.failed=failed;
        changed
    }

    fn selected(&self)->Pad {self.kit.as_ref().unwrap().pads[self.pad]}

    fn window(&self)->(usize,usize) {
        if let Some(drag)=&self.drag {return drag.window;}
        let len=self.kit.as_ref().unwrap().samples.len();
        let span=len/ZOOM[self.zoom];
        let p=self.selected();
        let point=if self.start {p.start}else{p.end};
        let left=point.saturating_sub(span/2).min(len-span);
        (left,left+span)
    }

    fn trim(&mut self,x:i32) {
        let Some(drag)=&self.drag else {return};
        let (lo,hi)=drag.window;
        let n=lo+(hi-lo)*(x-view::LEFT).clamp(0,view::WIDTH) as usize/view::WIDTH as usize;
        let k=self.kit.as_mut().unwrap();
        k.trim(self.pad,drag.start,n);
        self.dirty=drag.dirty || k.pads[self.pad]!=drag.before;
    }

    fn activate(&mut self,key:Action) {
        use Action::*;
        let confirmed=self.armed.take()==Some(key);
        self.note="";
        match key {
            Record|Open if self.dirty && !confirmed=>{
                self.armed=Some(key);
                self.note="Tap again to replace the unsaved take.";
            }
            Record=>{
                self.output.stop();
                self.clear_touches();
                self.capture=Some(capture::Capture::start());
            }
            Stop=>if let Some(c)=&self.capture {c.stop();},
            Cancel=>{self.capture=None;self.note="Recording discarded.";}
            Saved=>{self.output.stop();self.saved=true;}
            Back=>{self.saved=false;self.edit=false;}
            Delete if !confirmed=>{self.armed=Some(key);self.note="Tap again to remove the saved kit.";}
            Open|Save|Delete=>self.disk(key,confirmed),
            Edit=>{self.edit=true;self.start=true;self.zoom=0;}
            Previous|Next=>{
                self.pad=(self.pad+if key==Next {1}else{PADS-1})%PADS;
                self.start=true;
            }
            Edge(start)=>self.start=start,
            Zoom(by)=>self.zoom=self.zoom.saturating_add_signed(by as isize).min(ZOOM.len()-1),
            Nudge(by)=>{
                let p=self.selected();
                let edge=if self.start {p.start}else{p.end};
                let at=edge.saturating_add_signed(by as isize*(RATE/1000) as isize);
                let k=self.kit.as_mut().unwrap();
                k.trim(self.pad,self.start,at);
                self.dirty|=k.pads[self.pad]!=p;
            }
            Pitch(_)|Reverse|Group=>{
                let p=&mut self.kit.as_mut().unwrap().pads[self.pad];
                let old=*p;
                match key {
                    Pitch(d)=>p.pitch=(p.pitch+d).clamp(-12,12),
                    Reverse=>p.reverse=!p.reverse,
                    Group=>p.group=(p.group+1)%(GROUPS+1),
                    _=>{}
                }
                self.dirty|=*p!=old;
            }
            Test=>self.trigger(self.pad),
            Silence=>self.output.stop(),
            Hit(_)|Wave=>{}
        }
    }

    fn trigger(&mut self,i:usize) {
        self.pad=i;
        self.note="";
        self.armed=None;
        if let Some(kit)=&self.kit {self.output.hit(kit,i);}
    }

    fn offers_help(&self) -> bool {
        self.capture.is_none() && self.job.is_none()
    }

    fn touch(&mut self,e:Event)->bool {
        let idle = self.offers_help() && self.down.is_none() && self.slots == [None;16];
        let was_open = self.guide.open();
        if self.guide.handle(&e, idle) {
            if !was_open && self.guide.open() {
                self.output.stop();
                if self.armed.take().is_some() { self.note = ""; }
            }
            return true;
        }
        if self.job.is_some() {return false;}
        if e.kind==MT_UP {
            if let Some(slot)=self.slots.get_mut(e.code as usize) {return slot.take().is_some();}
            return false;
        }
        if !matches!(e.kind,TOUCH_DOWN|TOUCH_UP|TOUCH_MOVE|MT_DOWN) {return false;}
        let action=view::hit(self,e.x,e.y);
        match e.kind {
            MT_DOWN=>{
                let (Some(Action::Hit(i)),Some(slot))=(action,self.slots.get_mut(e.code as usize)) else {return false};
                if slot.is_some() {return false;}
                *slot=Some(i);
                // One primary touch may also have a slot report.
                if self.primary!=Some(i) {self.trigger(i);}
            }
            TOUCH_DOWN=>{
                self.down=action;
                match action {
                    Some(Action::Hit(i))=>{
                        self.primary=Some(i);
                        if !self.slots.contains(&Some(i)) {self.trigger(i);}
                    }
                    Some(Action::Wave)=>{
                        let window=self.window();
                        let p=self.selected();
                        let at=window.0+(window.1-window.0)*(e.x-view::LEFT).clamp(0,view::WIDTH) as usize/view::WIDTH as usize;
                        let near=(window.1-window.0)/20;
                        let (ds,de)=(p.start.abs_diff(at),p.end.abs_diff(at));
                        if ds.min(de)<near {self.start=ds<=de;}
                        self.drag=Some(Drag {window,start:self.start,before:p,dirty:self.dirty});
                        self.trim(e.x);
                    }
                    _=>{}
                }
            }
            TOUCH_MOVE if self.drag.is_some()=>self.trim(e.x),
            TOUCH_UP=>{
                self.primary=None;
                let key=self.down.take();
                if self.drag.is_some() {
                    self.trim(e.x);
                    self.drag=None;
                } else if let Some(k)=key.filter(|k|Some(*k)==action) {self.activate(k);}
            }
            _=>return false,
        }
        true
    }
}

fn main()->io::Result<()> {
    let mut screen=Screen::open()?;
    let mut c=screen.canvas();
    let events=events()?;
    let _=violet::enable_multitouch();
    let fonts=fp::Typography::load();
    let mut a=App::new(Path::new(FILE));
    let mut focused=true;
    let mut dirty=true;
    let mut recent=Instant::now();
    loop {
        dirty|=a.poll();
        dirty |= a.guide.tick();
        if dirty && focused {
            view::draw(&a,&mut c,&fonts,fp::g(),fp::b());
            a.guide.draw(&mut c, &fonts);
            screen.show_all(&c);
            dirty=false;
        }
        let busy=a.capture.is_some() || a.job.is_some() || a.active!=0 ||
            recent.elapsed()<Duration::from_millis(200);
        let wait=if busy {Duration::from_millis(24)} else {Duration::from_secs(3600)};
        match events.recv_timeout(a.guide.wait(wait)) {
            Ok(e) if e.kind==LIFECYCLE && e.value==QUIT=>break,
            Ok(e) if e.kind==LIFECYCLE && e.value==FOCUS_LOST=>{a.blur();focused=false;}
            Ok(e) if e.focus_gained()=>{fp::refresh();focused=true;dirty=true;}
            Ok(e) if focused=>{dirty|=a.touch(e);recent=Instant::now();}
            Err(RecvTimeoutError::Disconnected)=>break,
            _=>{}
        }
    }
    a.blur();
    Ok(())
}

#[cfg(test)]
mod tests;
