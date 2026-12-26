//! One-shot sampler. All audio writes and resampling run outside the UI.
use crate::kit::{crossing, Kit, Pad, MIN_PAD, PADS, RATE};
use std::{fs::OpenOptions, io::Write, sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering},
          mpsc::{self, Receiver, SyncSender}}, time::{Duration, Instant}};

const OUT: usize=48_000;
const BLOCK: usize=OUT/200;
const FADE: usize=OUT/500;
const VOICES: usize=PADS*2;

struct Strike {
    samples: Arc<[i16]>,
    pad: Pad,
    index: usize,
    generation: usize,
}

impl Strike {
    fn new(kit:&Kit,index:usize,generation:usize) -> Self {
        Self {samples:kit.samples.clone(), pad:kit.pads[index], index, generation}
    }
}

struct Voice {
    strike: Strike,
    speed: f64,
    played: usize,
    duration: usize,
    releasing: Option<usize>,
}

fn sample(s:&[i16],position:f64) -> f32 {
    let i=position as usize;
    let a=s[i] as f32;
    let b=s[(i+1).min(s.len()-1)] as f32;
    a + (b-a)*(position-i as f64) as f32
}

impl Voice {
    fn new(mut strike:Strike) -> Self {
        let p=&mut strike.pad;
        let s=&strike.samples;
        p.start=crossing(s,p.start,p.start,p.end-MIN_PAD);
        p.end=crossing(s,p.end,p.start+MIN_PAD,p.end);
        let speed=RATE as f64/OUT as f64*2f64.powf(p.pitch as f64/12.);
        let duration=((p.end-p.start) as f64/speed).ceil() as usize;
        Self {strike, speed, played:0, duration, releasing:None}
    }
    fn release(&mut self) { self.releasing.get_or_insert(self.played); }
    fn done(&self) -> bool {
        self.played>=self.duration || self.releasing.is_some_and(|i| self.played>=i+FADE)
    }
    fn next(&mut self) -> f32 {
        if self.done() {return 0.;}
        let p=self.strike.pad;
        let s=&self.strike.samples[p.start..p.end];
        let i=self.played;
        let mut position=(i as f64*self.speed).min((s.len()-1) as f64);
        if p.reverse {position=(s.len()-1) as f64-position;}
        let ramp=i.min(self.duration-1-i).min(FADE);
        let tail=self.releasing.map_or(FADE,|from|FADE-1-(i-from));
        let gain=(ramp*tail) as f32/(FADE*FADE) as f32;
        self.played+=1;
        sample(s,position)*gain
    }
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
}

impl Mixer {
    fn strike(&mut self, hit:Strike) {
        if self.voices.len()>=VOICES {return;}
        for old in &mut self.voices {
            let other=&old.strike;
            if hit.index==other.index || (hit.pad.group!=0 && hit.pad.group==other.pad.group) {
                old.release();
            }
        }
        self.voices.push(Voice::new(hit));
    }

    fn render(&mut self, bytes:&mut [u8]) {
        for frame in bytes.chunks_exact_mut(4) {
            let mixed:f32=self.voices.iter_mut().map(Voice::next).sum();
            let out=(mixed*0.7).clamp(-32767.,32767.) as i16;
            frame[..2].copy_from_slice(&out.to_le_bytes());
            frame[2..].copy_from_slice(&out.to_le_bytes());
        }
        self.voices.retain(|v|!v.done());
    }
}

#[derive(Default)]
struct Status {
    generation: AtomicUsize,
    active: AtomicUsize,
    failed: AtomicBool,
}

pub struct Output {
    tx: SyncSender<Strike>,
    status: Arc<Status>,
}

impl Output {
    pub fn new() -> Self {
        let (tx,rx)=mpsc::sync_channel(16);
        let status=Arc::new(Status::default());
        #[cfg(not(test))]
        {
            let state=status.clone();
            let _=std::thread::Builder::new().name("pad-mixer".into()).spawn(move|| worker(rx,state));
        }
        #[cfg(test)]
        drop(rx);
        Self {tx,status}
    }
    pub fn hit(&self,kit:&Kit,i:usize) {
        let generation=self.status.generation.load(Ordering::Acquire);
        let hit=Strike::new(kit,i,generation);
        self.status.failed.store(false,Ordering::Relaxed);
        if self.tx.try_send(hit).is_err() {
            self.status.failed.store(true,Ordering::Relaxed);
        }
    }
    pub fn stop(&self) {self.status.generation.fetch_add(1,Ordering::AcqRel);}
    pub fn failed(&self) -> bool {self.status.failed.load(Ordering::Relaxed)}
    pub fn active(&self) -> usize {self.status.active.load(Ordering::Relaxed)}
}

impl Drop for Output {
    fn drop(&mut self) {self.stop();}
}

#[cfg_attr(test,allow(dead_code))]
fn worker(rx:Receiver<Strike>, state:Arc<Status>) {
    let current=||state.generation.load(Ordering::Acquire);
    let mut mix=Mixer {voices:Vec::with_capacity(VOICES)};
    let mut buffer=[0u8;BLOCK*4];
    while let Ok(hit)=rx.recv() {
        if hit.generation!=current() {continue;}
        let Ok(mut file)=OpenOptions::new().write(true).open("/dev/violet/audio") else {
            state.failed.store(true,Ordering::Relaxed);
            continue;
        };
        mix.strike(hit);
        let mut due=Instant::now();
        while !mix.voices.is_empty() {
            while let Ok(hit)=rx.try_recv() {
                if hit.generation==current() {mix.strike(hit);}
            }
            let mut mask=0;
            for v in &mut mix.voices {
                if v.strike.generation!=current() {v.release();}
                if v.releasing.is_none() {mask|=1<<v.strike.index;}
            }
            state.active.store(mask,Ordering::Relaxed);
            mix.render(&mut buffer);
            if file.write_all(&buffer).is_err() {
                state.failed.store(true,Ordering::Relaxed);
                mix.voices.clear();
                break;
            }
            due+=Duration::from_millis(5);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
        state.active.store(0,Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::{impulses,MIN_TAKE};
    #[test]
    fn linear_interpolation_and_pitch_ratios() {
        assert_eq!(sample(&[0,1000,-1000],0.25),250.);
        assert_eq!(sample(&[0,1000,-1000],1.75),-500.);
        let mut kit=Kit::new(impulses(MIN_TAKE)).unwrap();
        kit.pads[0].end=MIN_TAKE;
        for (pitch,frames) in [(-12,48000),(0,24000),(12,12000)] {
            kit.pads[0].pitch=pitch;
            let mut v=Voice::new(Strike::new(&kit,0,0));
            assert_eq!(v.duration,frames);
            assert_eq!(v.next(),0.);
            v.played=frames-1;
            assert_eq!(v.next(),0.);
            assert!(v.done());
        }
    }

    #[test]
    fn reverse_interpolates_from_last_sample_and_release_fades() {
        let mut input=vec![500;MIN_TAKE];
        input[MIN_TAKE-41]=9500;
        let mut k=Kit::new(input).unwrap();
        k.pads[0].end=MIN_TAKE;
        k.pads[0].reverse=true;
        let mut v=Voice::new(Strike::new(&k,0,0));
        v.played=120;
        assert_eq!(v.next(),9500.);
        v.release();
        for _ in 0..FADE-1 {v.next();}
        assert_eq!(v.next(),0.);
        assert!(v.done());
    }

    #[test]
    fn polyphony_choke_groups_and_bounded_retriggering() {
        let mut k=Kit::new(impulses(RATE*2)).unwrap();
        k.pads[1].group=2;
        k.pads[2].group=2;
        let mut mix=Mixer::default();
        for i in 0..3 {mix.strike(Strike::new(&k,i,0));}
        assert_eq!(mix.voices.len(),3);
        assert!(mix.voices[1].releasing.is_some());
        let mut pcm=[0;BLOCK*4];
        mix.render(&mut pcm);
        assert_eq!(mix.voices.len(),2);
        assert!(pcm.chunks_exact(4).all(|f|f[..2]==f[2..]));
        assert!(pcm.iter().any(|&x|x!=0));
        for _ in 0..80 {mix.strike(Strike::new(&k,0,0));}
        assert_eq!(mix.voices.len(),VOICES);
        mix.render(&mut pcm);
        assert_eq!(mix.voices.len(),2);
    }
}
