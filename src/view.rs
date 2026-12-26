use crate::{App,Action,ZOOM,kit::{RATE,LIMIT,PADS}};
use violet::{Canvas,Color,Rect,mix,faceplate::{self as fp,Roles,Typography,studio::rect}};
use Action::*;

pub const LEFT:i32=50;
pub const WIDTH:i32=620;

struct Button {
    key:Action,
    area:[f32;4],
    label:String,
    strong:bool,
    enabled:bool,
}

fn group(n:u8)->String {
    if n==0 {"Choke off".into()} else {format!("Choke {}",(b'A'+n-1) as char)}
}

fn buttons(a:&App)->Vec<Button> {
    let mut v=Vec::new();
    let mut add=|key,area,s:&str,strong,enabled|v.push(Button {key,area,label:s.to_owned(),strong,enabled});
    if let Some(c)=&a.capture {
        if c.live() {
            add(Stop,[12.,543.,336.,66.],if c.stopping(){"Finishing…"}else{"Stop and slice"},true,!c.stopping());
        }
        add(Cancel,[12.,625.,336.,56.],if c.live(){"Discard take"}else{"Cancel"},false,true);
    } else if a.saved {
        add(Open,[12.,382.,336.,59.],if a.armed==Some(Open){"Replace draft"}else{"Open saved kit"},true,true);
        add(Delete,[12.,451.,336.,56.],if a.armed==Some(Delete){"Confirm delete"}else{"Delete saved kit"},false,true);
        add(Back,[12.,625.,336.,56.],"Back",false,true);
    } else if a.kit.is_none() {
        add(Record,[12.,541.,336.,66.],"Record",true,true);
        add(Saved,[12.,625.,336.,56.],"Saved kit",false,true);
    } else if a.edit {
        let p=a.selected();
        add(Previous,[12.,86.,74.,46.],"Prev",false,true);
        add(Next,[274.,86.,74.,46.],"Next",false,true);
        add(Wave,[18.,151.,324.,154.],"",false,true);
        add(Edge(true),[12.,325.,166.,49.],&format!("In   {:.3} s",p.start as f32/RATE as f32),a.start,true);
        add(Edge(false),[182.,325.,166.,49.],&format!("Out   {:.3} s",p.end as f32/RATE as f32),!a.start,true);
        add(Nudge(-1),[12.,382.,166.,46.],"−1 ms",false,true);
        add(Nudge(1),[182.,382.,166.,46.],"+1 ms",false,true);
        add(Zoom(-1),[12.,445.,69.,46.],"−",false,a.zoom>0);
        add(Zoom(1),[279.,445.,69.,46.],"+",false,a.zoom+1<ZOOM.len());
        add(Pitch(-1),[12.,497.,69.,46.],"−",false,p.pitch > -12);
        add(Pitch(1),[279.,497.,69.,46.],"+",false,p.pitch < 12);
        add(Reverse,[12.,558.,166.,48.],if p.reverse{"Reversed"}else{"Reverse"},p.reverse,true);
        add(Group,[182.,558.,166.,48.],&group(p.group),p.group!=0,true);
        add(Test,[12.,627.,166.,57.],"Audition",false,true);
        add(Back,[182.,627.,166.,57.],"Done",true,true);
    } else {
        add(Record,[12.,86.,109.,48.],if a.armed==Some(Record){"Record now"}else{"Record"},false,true);
        add(Saved,[125.,86.,109.,48.],"Saved",false,true);
        add(Save,[238.,86.,110.,48.],if a.armed==Some(Save){"Replace"}else{"Save kit"},true,true);
        add(Silence,[12.,294.,113.,49.],"Stop all",false,true);
        add(Edit,[129.,294.,219.,49.],&format!("Edit pad {:02}",a.pad+1),false,true);
        for i in 0..PADS {
            let x=12.+85.*(i%4) as f32;
            let y=359.+113.*(i/4) as f32;
            add(Hit(i),[x,y,81.,109.],"",a.pad==i,true);
        }
    }
    v
}

pub fn hit(a:&App,px:i32,py:i32)->Option<Action> {
    let (u,v)=(px as f32/2.,py as f32/2.);
    for b in buttons(a) {
        let [x,y,w,h]=b.area;
        if b.enabled && (x..x+w).contains(&u) && (y..y+h).contains(&v) {return Some(b.key);}
    }
    None
}

fn style(size:f32)->fp::Style {fp::Style {size,line:20.,weight:500,..fp::t().body}}
fn label(c:&mut Canvas,f:&Typography,s:&str,x:f32,y:f32,size:f32,col:Color) {
    f.label_mid(c,style(size),s,x-90.,x+90.,y-10.,col);
}

/// Peak envelope of the visible samples. Narrow impulses remain visible at 1×.
fn wave(c:&mut Canvas,s:&[i16],r:Rect,col:Color) {
    let n=r.width() as usize;
    let mid=(r.y0+r.y1)/2;
    for j in 0..n {
        let begin=s.len()*j/n;
        let end=(s.len()*(j+1)/n).max(begin+1);
        let peak=s[begin..end].iter().map(|v|v.unsigned_abs()).max().unwrap_or(0);
        let h=(peak as i32*r.height()/65536).max(1);
        let x=r.x0+j as i32;
        c.fill(Rect::new(x,mid-h,x+1,mid+h),col);
    }
}

fn waveform(a:&App,c:&mut Canvas,f:&Typography,b:&Roles) {
    let k=a.kit.as_ref().unwrap();
    let p=a.selected();
    let (lo,hi)=if a.edit {a.window()} else {(0,k.samples.len())};
    let px=|i:usize| LEFT+((i.clamp(lo,hi)-lo)*WIDTH as usize/(hi-lo)) as i32;
    let (x0,x1)=(px(p.start),px(p.end));
    let (top,bottom)=if a.edit {(336,574)}else{(372,536)};
    let r=Rect::new(LEFT,top,LEFT+WIDTH,bottom);
    c.round_rect(rect(12.,146.,336.,if a.edit{163.}else{137.}),40.,b.key);
    if !a.edit {
        f.label(c,style(14.),&format!("Pad {:02}",a.pad+1),25.,155.,b.ink_1);
        let dur=(p.end-p.start) as f32/RATE as f32;
        let status=format!("{dur:.3} s    {:+} st    {}",p.pitch,if p.reverse{"Reverse"}else{"Forward"});
        f.label_end(c,style(13.),&status,335.,155.,b.ink_2);
    }
    c.fill(Rect::new(x0,top,x1,bottom),mix(b.key,b.ink_1,0.13));
    wave(c,&k.samples[lo..hi],r,b.ink_2);
    for (x,is_start,at) in [(x0,true,p.start),(x1,false,p.end)] {
        if !(lo..=hi).contains(&at) {continue;}
        let col=if !a.edit || is_start==a.start {b.ink_1}else{b.ink_3};
        c.fill(Rect::new(x-2,top-5,x+2,bottom+5),col);
        if a.edit {c.circle(x as f32,if is_start{top-5}else{bottom+5} as f32,10.,col);}
    }
}

fn button(a:&App,c:&mut Canvas,f:&Typography,b:&Roles,k:&Button) {
    if k.key==Wave {return;}
    let [x,y,w,h]=k.area;
    let (cx,cy)=(x+w/2.,y+h/2.);
    let mut pressed=a.down==Some(k.key);
    if let Hit(i)=k.key {pressed|=a.slots.contains(&Some(i)) || a.active&(1<<i)!=0;}
    let (bg,ink)=if pressed && matches!(k.key,Hit(_)) {(b.active,b.on_active)}
        else if k.strong {(if pressed{b.strong_pressed}else{b.strong},b.on_strong)}
        else {(if pressed{b.key_pressed}else{b.key},if k.enabled{b.ink_1}else{b.ink_3})};
    c.round_rect(rect(x,y,w,h),if h>55. {37.}else{30.},bg);
    if let Hit(i)=k.key {
        let kit=a.kit.as_ref().unwrap();
        let pad=kit.pads[i];
        label(c,f,&format!("{:02}",i+1),cx,y+24.,19.,ink);
        wave(c,&kit.samples[pad.start..pad.end],rect(x+10.,y+38.,w-20.,30.),ink);
        let mut info=format!("{:+}",pad.pitch);
        if pad.reverse {info.push_str(" R");}
        if pad.group>0 {info.push(' '); info.push((b'A'+pad.group-1) as char);}
        label(c,f,&info,cx,y+85.,13.,ink);
    } else {
        let color=if k.key==Delete {b.fault}else{ink};
        label(c,f,&k.label,cx,cy,if h>55.{16.}else{14.},color);
    }
}

fn intro(c:&mut Canvas,f:&Typography,b:&Roles,saved:bool) {
    let y=if saved {110.}else{168.};
    let h=if saved {226.}else{282.};
    c.round_rect(rect(12.,y,336.,h),54.,b.key);
    for i in 0..12 {
        let x=127.+(i%4) as f32*27.;
        let top=y+35.+(i/4) as f32*27.;
        let color=if [0,3,5,10].contains(&i) {b.ink_1}else{mix(b.key,b.ink_1,0.20)};
        c.round_rect(rect(x,top,23.,23.),12.,color);
    }
    let title=if saved {"Saved kit"} else {"Turn a clap into a beat"};
    label(c,f,title,180.,y+144.,21.,b.ink_1);
    if saved {
        label(c,f,"Tap Save kit after recording to keep one kit.",180.,y+182.,14.,b.ink_2);
    } else {
        label(c,f,"Tap Record, clap twice, then Stop and slice.",180.,y+185.,14.,b.ink_2);
        label(c,f,"Tap the pads to play 12 short samples.",180.,y+206.,14.,b.ink_2);
        label(c,f,"Use Save kit to keep your recording.",180.,y+247.,13.,b.ink_2);
    }
}

pub fn draw(a:&App,c:&mut Canvas,f:&Typography,g:&Roles,b:&Roles) {
    c.fill(c.bounds(),g.chassis);
    if a.offers_help() {
        crate::help::header_ink(c,f,"Sample Chopper",crate::SUBTITLE,g.ink_1,g.ink_2);
    } else {
        label(c,f,"Sample Chopper",180.,46.,18.,g.ink_1);
        label(c,f,crate::SUBTITLE,180.,68.,13.,g.ink_2);
    }
    if let Some(rec)=&a.capture {
        let live=rec.live();
        if live {c.circle(360.,352.,25.,g.fault);}
        label(c,f,if live {"Recording"}else{"Waiting for microphone"},180.,221.,21.,if live{g.fault}else{g.ink_1});
        label(c,f,&format!("{:.2} s",rec.count() as f32/RATE as f32),180.,280.,35.,g.ink_1);
        c.round_rect(rect(28.,327.,304.,7.),7.,g.recess);
        let w=rec.count() as f32/LIMIT as f32*304.;
        if w>1. {c.round_rect(rect(28.,327.,w,7.),7.,g.fault);}
        for i in 0..28 {
            let col=if rec.peak()*28.>i as f32 {g.ink_1}else{g.ink_4};
            c.round_rect(rect(28.+i as f32*11.,381.,7.,38.),7.,col);
        }
        label(c,f,"Stops automatically at six seconds",180.,474.,14.,g.ink_2);
    } else if a.saved || a.kit.is_none() {
        intro(c,f,b,a.saved);
    } else {
        waveform(a,c,f,b);
        if a.edit {
            label(c,f,&format!("Pad {:02}",a.pad+1),180.,109.,17.,g.ink_1);
            label(c,f,&format!("Zoom   {}×",ZOOM[a.zoom]),180.,468.,15.,g.ink_1);
            label(c,f,&format!("Pitch   {:+} st",a.selected().pitch),180.,520.,15.,g.ink_1);
        }
    }
    for key in buttons(a) {button(a,c,f,b,&key);}
    let tip=if a.capture.is_some(){""}
        else if a.job.is_some(){"Working…"}
        else if !a.note.is_empty(){a.note}
        else if a.failed {"Audio unavailable. Try again."}
        else if a.edit {"Select In or Out, then drag the waveform."}
        else if !a.saved && a.kit.is_some() && a.dirty {"Unsaved kit · Save to keep this take"}
        else if !a.saved && a.kit.is_some() {"Tap pads together to layer slices."}
        else {""};
    label(c,f,tip,180.,722.,13.,g.ink_2);
    fp::home_indicator(c);
}
