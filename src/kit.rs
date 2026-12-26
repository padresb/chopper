//! Mono 16 kHz recording and twelve independent sample ranges, end exclusive.
use std::{fs, io::{self, Read, Write}, path::Path, sync::Arc};

pub const RATE: usize = 16_000;
pub const LIMIT: usize = RATE * 6;
pub const MIN_TAKE: usize = RATE / 2;
pub const MIN_PAD: usize = RATE / 100;
pub const PADS: usize = 12;
pub const GROUPS: u8 = 4;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Pad {
    pub start: usize,
    pub end: usize,
    pub pitch: i8,
    pub reverse: bool,
    pub group: u8,
}

impl Pad {
    pub fn valid(self, len: usize) -> bool {
        self.end <= len && self.end.saturating_sub(self.start) >= MIN_PAD &&
            (-12..=12).contains(&self.pitch) && self.group <= GROUPS
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Kit {
    pub samples: Arc<[i16]>,
    pub pads: [Pad; PADS],
}

impl Kit {
    pub fn new(samples: Vec<i16>) -> Option<Self> {
        if !(MIN_TAKE..=LIMIT).contains(&samples.len()) { return None; }
        let cuts = boundaries(&samples);
        let pads = std::array::from_fn(|i| Pad {
            start: cuts[i], end: cuts[i+1], ..Pad::default()
        });
        Some(Kit { samples: samples.into(), pads })
    }

    pub fn trim(&mut self, i: usize, start: bool, at: usize) {
        let pad = &mut self.pads[i];
        if start { pad.start = at.min(pad.end - MIN_PAD); }
        else { pad.end = at.clamp(pad.start + MIN_PAD, self.samples.len()); }
    }

    // Store the source once. Each pad is a range and a few playback settings.
    fn encode(&self) -> Vec<u8> {
        let mut bytes = b"CHP1".to_vec();
        bytes.extend_from_slice(&(self.samples.len() as u32).to_le_bytes());
        for pad in self.pads {
            bytes.extend_from_slice(&(pad.start as u32).to_le_bytes());
            bytes.extend_from_slice(&(pad.end as u32).to_le_bytes());
            bytes.extend_from_slice(&[pad.pitch as u8, pad.reverse as u8, pad.group]);
        }
        for sample in self.samples.iter() { bytes.extend_from_slice(&sample.to_le_bytes()); }
        bytes.extend_from_slice(&checksum(&bytes).to_le_bytes());
        bytes
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        const BASE: usize = 8 + PADS * 11;
        if bytes.len() < BASE+4 || !bytes.starts_with(b"CHP1") { return None; }
        let read = |offset: usize| u32::from_le_bytes(bytes[offset..offset+4].try_into().unwrap());
        let n = read(4) as usize;
        if !(MIN_TAKE..=LIMIT).contains(&n) || bytes.len() != BASE+2*n+4 { return None; }
        let end = bytes.len()-4;
        if read(end) != checksum(&bytes[..end]) { return None; }
        let mut pads = [Pad::default(); PADS];
        for (i, pad) in pads.iter_mut().enumerate() {
            let at = 8 + 11*i;
            *pad = Pad { start: read(at) as usize, end: read(at+4) as usize,
                pitch: bytes[at+8] as i8, reverse: bytes[at+9] == 1, group: bytes[at+10] };
            if !pad.valid(n) || bytes[at+9] > 1 { return None; }
        }
        let samples = bytes[BASE..end].chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        Some(Self { samples, pads })
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let mut bytes = Vec::new();
        fs::File::open(path)?.take((2*LIMIT+256) as u64).read_to_end(&mut bytes)?;
        Self::decode(&bytes).ok_or_else(|| io::Error::other("invalid kit"))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let temp = path.with_extension("tmp");
        let write = || -> io::Result<()> {
            if let Some(dir) = path.parent() { fs::create_dir_all(dir)?; }
            let mut out = fs::File::create(&temp)?;
            out.write_all(&self.encode())?;
            out.sync_all()?;
            drop(out);
            fs::rename(&temp,path)
        };
        let result = write();
        if result.is_err() { let _ = fs::remove_file(temp); }
        result
    }
}

fn checksum(data:&[u8]) -> u32 {
    let mut a=1;
    let mut b=0;
    for &v in data {
        a=(a+u32::from(v))%65521;
        b=(b+a)%65521;
    }
    (b<<16)|a
}

/// Measure the jump above a decaying short-term energy estimate. Rank
/// attacks by strength, coalesce nearby peaks, then split the widest gaps
/// if there are fewer distinct attacks than pads.
fn boundaries(samples:&[i16]) -> Vec<usize> {
    const HOP: usize = RATE/200;
    let mut energy=0u64;
    let mut candidates=Vec::new();
    for (i,row) in samples.chunks_exact(HOP).enumerate() {
        let next = row.iter().map(|&s| i64::from(s).pow(2) as u64).sum::<u64>()/HOP as u64;
        if next>energy*3 && next>256*256 {
            let peak = row.iter().map(|s| s.unsigned_abs()).max().unwrap();
            let offset = row.iter().position(|s| s.unsigned_abs()>peak/5).unwrap_or(0);
            let at = (i*HOP+offset).saturating_sub(RATE/500);
            candidates.push((next-energy, at));
        }
        energy = if next>energy {next} else {(3*energy+next)/4};
    }
    candidates.sort_unstable_by(|a,b| b.0.cmp(&a.0));
    let mut cuts = vec![0,samples.len()];
    let apart = (samples.len()/PADS/2).min(RATE/18).max(MIN_PAD);
    for (_, at) in candidates {
        if cuts.iter().all(|&c| c.abs_diff(at)>=apart) { cuts.push(at); }
        if cuts.len()>PADS { break; }
    }
    cuts.sort_unstable();
    while cuts.len()<=PADS {
        let (i,pair) = cuts.windows(2).enumerate().max_by_key(|(_,p)| p[1]-p[0]).unwrap();
        cuts.insert(i+1,(pair[0]+pair[1])/2);
    }
    cuts
}

/// Find the nearest zero or polarity change within 2 ms of an edit. The
/// caller bounds the search so no neighboring material enters the slice.
pub fn crossing(s:&[i16], at:usize, lo:usize, hi:usize) -> usize {
    let start=at.saturating_sub(RATE/500).max(lo);
    let end=(at+RATE/500).min(hi);
    (start..=end).filter(|&i| i==s.len() || s[i]==0 ||
        (i>0 && (s[i-1]<0)!=(s[i]<0))).min_by_key(|&i| i.abs_diff(at)).unwrap_or(at)
}

#[cfg(test)]
pub fn impulses(n:usize) -> Vec<i16> {
    let mut wave = vec![0i16; n];
    for i in 0..PADS {
        let start = i*n/PADS + RATE/200;
        let length = (n/PADS - RATE/100).min(800+137*i);
        for j in 0..length {
            let amp = (15_000 + ((i*5749)%15_000)) * (length-j) / length;
            let x = (j*13331+i*127)%65521;
            wave[start+j] = (((x as i32 - 32760)*amp as i32)/32768) as i16;
        }
    }
    wave
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn energy_attacks_mid_block_and_quiet_fallback() {
        let k = Kit::new(impulses(RATE*3)).unwrap();
        for (i,p) in k.pads.iter().enumerate() {
            let attack = i*RATE/4 + RATE/200;
            assert!(p.start<=attack && attack-p.start<=RATE/200);
            assert!(p.valid(k.samples.len()));
        }
        for n in [MIN_TAKE, LIMIT] {
            for level in [0, i16::MIN, i16::MAX] {
                let k = Kit::new(vec![level;n]).unwrap();
                assert_eq!(k.pads[0].start,0);
                assert_eq!(k.pads[PADS-1].end,n);
                assert!(k.pads.iter().all(|p| p.valid(n)));
                assert!(k.pads.windows(2).all(|p| p[0].end==p[1].start));
            }
        }
    }

    #[test]
    fn crossing_never_expands_edited_boundaries() {
        let mut s=vec![1234;800];
        s[207..].fill(-1234);
        assert_eq!(crossing(&s,199,199,500),207);
        assert_eq!(crossing(&s,210,210,500),210);
        assert_eq!(crossing(&s,217,20,217),207);
    }

    #[test]
    fn kit_roundtrips_source_pads_and_rejects_truncation_or_bad_ranges() {
        let dir=std::env::temp_dir().join(format!("chopper-kit-{}",std::process::id()));
        let path=dir.join("take.chp");
        let mut k=Kit::new(impulses(LIMIT)).unwrap();
        k.trim(0,true,144);
        k.trim(3,false,200);
        k.pads[0].pitch=-12;
        k.pads[2].pitch=12;
        k.pads[2].reverse=true;
        k.pads[2].group=3;
        k.save(&path).unwrap();
        assert_eq!(Kit::load(&path).unwrap(),k);
        let mut bad=k.encode();
        bad[20]^=1;
        assert!(Kit::decode(&bad).is_none());
        assert!(Kit::decode(&bad[..bad.len()-1]).is_none());
        k.pads[1].start=LIMIT;
        assert!(Kit::decode(&k.encode()).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
