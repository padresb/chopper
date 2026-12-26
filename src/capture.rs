//! The recorder is created only by a Record tap. No audio is written to disk.
use crate::kit::{Kit, LIMIT};
use std::{fs::File, io::Read, os::fd::AsRawFd, sync::{mpsc::{self, Receiver, TryRecvError},
    Arc, atomic::{AtomicBool, AtomicUsize, Ordering}}, thread, time::{Duration, Instant}};

pub type Take=Result<Kit,&'static str>;
const UNAVAILABLE:&str="Microphone unavailable.";

#[derive(Default)]
struct State {
    stopped: AtomicBool,
    live: AtomicBool,
    count: AtomicUsize,
    peak: AtomicUsize,
}

impl State {
    fn stopped(&self)->bool {self.stopped.load(Ordering::Acquire)}
}

pub struct Capture {
    state: Arc<State>,
    rx: Receiver<Take>,
}

impl Capture {
    pub fn start()->Self {
        let (tx,rx)=mpsc::channel();
        let state=Arc::new(State::default());
        #[cfg(not(test))]
        {
            let shared=state.clone();
            let _=thread::Builder::new().name("record".into()).spawn(move || {
                let _=tx.send(record(&shared));
            });
        }
        #[cfg(test)]
        drop(tx);
        Self {state,rx}
    }
    pub fn stop(&self) {self.state.stopped.store(true,Ordering::Release);}
    pub fn stopping(&self)->bool {self.state.stopped()}
    pub fn live(&self)->bool {self.state.live.load(Ordering::Acquire)}
    pub fn count(&self)->usize {self.state.count.load(Ordering::Relaxed)}
    pub fn peak(&self)->f32 {self.state.peak.load(Ordering::Relaxed) as f32/32768.}
    pub fn poll(&self)->Option<Take> {
        match self.rx.try_recv() {
            Err(TryRecvError::Empty)=>None,
            Err(TryRecvError::Disconnected)=>Some(Err(UNAVAILABLE)),
            Ok(result)=>Some(result),
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {self.stop();}
}

fn consent(s:&State, mut check:impl FnMut()->String) -> Result<(),&'static str> {
    let start=Instant::now();
    while !s.stopped() && start.elapsed()<Duration::from_secs(30) {
        match check().as_str() {
            "allow" if !s.stopped()=>return Ok(()),
            "deny"=>return Err("Microphone access denied."),
            "pending"=>thread::sleep(Duration::from_millis(80)),
            _=>return Err(UNAVAILABLE),
        }
    }
    Err(if s.stopped() {"Recording canceled."}else{"Microphone permission timed out."})
}

#[cfg_attr(test,allow(dead_code))]
fn record(s:&State)->Take {
    consent(s,||violet::sys("consent mic"))?;
    if s.stopped() {return Err("Recording canceled.");}
    s.live.store(true,Ordering::Release);
    let mut mic=File::open("/dev/violet/mic").map_err(|_|UNAVAILABLE)?;
    let mut wave=Vec::with_capacity(LIMIT);
    let mut bytes=[0u8;640];
    let mut partial=0;
    let started=Instant::now();
    let mut last=Instant::now();
    while !s.stopped() && wave.len()<LIMIT && started.elapsed()<Duration::from_secs(7) {
        let mut fd=libc::pollfd {fd:mic.as_raw_fd(),events:libc::POLLIN,revents:0};
        // SAFETY: fd contains one live descriptor and stays allocated for poll.
        let ready=unsafe {libc::poll(&mut fd,1,25)};
        if ready<0 || last.elapsed()>Duration::from_secs(2) {return Err(UNAVAILABLE);}
        if ready==0 {continue;}
        if s.stopped() {break;}
        let n=mic.read(&mut bytes[partial..]).map_err(|_|UNAVAILABLE)?;
        if n==0 {return Err(UNAVAILABLE);}
        last=Instant::now();
        let end=partial+n;
        let before=wave.len();
        append(&mut wave,&bytes[..end]);
        partial=end%2;
        if partial!=0 {bytes[0]=bytes[end-1];}
        let peak=wave[before..].iter().map(|v|v.unsigned_abs()).max().unwrap_or(0);
        s.peak.store(peak as usize,Ordering::Relaxed);
        s.count.store(wave.len(),Ordering::Relaxed);
    }
    drop(mic);
    s.live.store(false,Ordering::Release);
    Kit::new(wave).ok_or("Record at least half a second.")
}

fn append(wave:&mut Vec<i16>,bytes:&[u8]) {
    wave.extend(bytes.chunks_exact(2).take(LIMIT-wave.len()).map(|s|i16::from_le_bytes([s[0],s[1]])));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn denied_and_cancelled_requests_do_not_reach_recording() {
        let state=State::default();
        assert!(consent(&state,||"deny".into()).is_err());
        assert!(consent(&state,||"unsupported".into()).is_err());
        state.stopped.store(true,Ordering::Release);
        assert!(consent(&state,||panic!("must not request after cancel")).is_err());
        assert!(!state.live.load(Ordering::Relaxed));
    }
    #[test]
    fn mono_conversion_is_little_endian_and_capped() {
        let mut wave=vec![0;LIMIT-3];
        append(&mut wave,&[0,128,255,127,0,0,1,1]);
        assert_eq!(&wave[LIMIT-3..],&[i16::MIN,i16::MAX,0]);
    }
}

#[cfg(test)]
pub fn mock_recording()->Capture {
    let c=Capture::start();
    c.state.live.store(true,Ordering::Release);
    c.state.count.store(38000,Ordering::Relaxed);
    c.state.peak.store(19000,Ordering::Relaxed);
    c
}
