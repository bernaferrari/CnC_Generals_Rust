//! Puts pictures together into a film file. QuickTime with a JPEG for every
//! picture needs no encoder at all, and macOS turns it into an ordinary MP4
//! with a tool of its own. Elsewhere ffmpeg does, if there is one.
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use game_engine::common::clock::Instant;
use std::time::Duration;

/// Parts of a second in the file.
const RATE: u32 = 600;
/// Sixty pictures a second, also on a faster screen.
const APART: Duration = Duration::from_millis(15);
/// Pictures being compressed at once. A machine that cannot follow leaves
/// some out and the film still runs at the right speed.
const BUSY: usize = 6;
/// Wide enough for anywhere people share.
const WIDEST: u32 = 1920;

#[derive(Clone, Copy)]
struct Picture { at: Duration, place: u64, size: u32 }

struct Reel { out: io::BufWriter<std::fs::File>, at: u64, shape: Option<(u32, u32)>, pictures: Vec<Picture>, broken: Option<String> }

/// A film being made while the player watches.
pub(super) struct Film {
    path: PathBuf,
    started: Instant,
    last: Option<Instant>,
    reel: Arc<Mutex<Reel>>,
    busy: Arc<AtomicUsize>,
    done: bool,
}

/// One of the busy ones, also when its picture was never drawn.
struct Lane(Arc<AtomicUsize>);
impl Drop for Lane { fn drop(&mut self) { self.0.fetch_sub(1, SeqCst); } }

/// The first eight bytes of the pictures say how long they all are together.
const HEAD: u64 = 16;
/// What the file says about itself comes before.
const KIND: u64 = 20;

impl Film {
    pub(super) fn new(name: &str) -> Result<Self, String> {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).ok_or("There is no home folder.")?;
        let videos = ["Movies", "Videos"].iter().map(|d| home.join(d)).find(|d| d.is_dir()).unwrap_or(home).join("Generals Zero Hour");
        std::fs::create_dir_all(&videos).map_err(|e| e.to_string())?;
        let name = name.replace(['/', ':', '\\'], "-");
        let path = (1..).map(|n| videos.join(format!("{name} {n}.mov")))
            .find(|p| !p.exists() && !p.with_extension("mp4").exists()).ok_or("There is no free name.")?;
        Self::at(path).map_err(|e| e.to_string())
    }

    fn at(path: PathBuf) -> io::Result<Self> {
        let mut out = io::BufWriter::new(std::fs::File::create_new(&path)?);
        let kind = atom(b"ftyp", &[b"qt  ".as_slice(), &0u32.to_be_bytes(), b"qt  "].concat());
        out.write_all(&kind)?;
        out.write_all(&[0, 0, 0, 1])?;
        out.write_all(b"mdat")?;
        out.write_all(&[0; 8])?;
        let reel = Reel { out, at: KIND + HEAD, shape: None, pictures: Vec::new(), broken: None };
        Ok(Self { path, started: Instant::now(), last: None, reel: Arc::new(Mutex::new(reel)), busy: Default::default(), done: false })
    }

    /// Where the next frame goes, if one is wanted now.
    pub(super) fn next(&mut self) -> Option<ww3d_engine::PictureSink> {
        let now = Instant::now();
        if self.last.is_some_and(|last| now - last < APART) || self.busy.load(SeqCst) >= BUSY { return None; }
        self.last = Some(now);
        self.busy.fetch_add(1, SeqCst);
        let (lane, reel, at) = (Lane(self.busy.clone()), self.reel.clone(), now - self.started);
        Some(Box::new(move |width, height, pixels| {
            let _lane = lane;
            let made = develop(width, height, pixels);
            let mut reel = crate::lock_or_recover(&reel);
            if let Err(error) = made.and_then(|(jpeg, shape)| reel.add(at, &jpeg, shape)) { reel.broken.get_or_insert(error.to_string()); }
        }))
    }

    /// Waits for the last pictures and closes the file.
    pub(super) fn cut(mut self) -> Result<PathBuf, String> {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.busy.load(SeqCst) > 0 && Instant::now() < deadline { std::thread::sleep(Duration::from_millis(5)); }
        crate::lock_or_recover(&self.reel).close()?;
        self.done = true;
        let small = self.path.with_extension("mp4");
        if convert(&self.path, &small) {
            let _ = std::fs::remove_file(&self.path);
            return Ok(small);
        }
        let _ = std::fs::remove_file(&small);
        Ok(self.path.clone())
    }
}

impl Drop for Film {
    fn drop(&mut self) { if !self.done { let _ = std::fs::remove_file(&self.path); } }
}

impl Reel {
    fn add(&mut self, at: Duration, jpeg: &[u8], shape: (u32, u32)) -> io::Result<()> {
        // The window may have changed its shape. The film cannot.
        if *self.shape.get_or_insert(shape) != shape { return Ok(()); }
        self.out.write_all(jpeg)?;
        self.pictures.push(Picture { at, place: self.at, size: jpeg.len() as u32 });
        self.at += jpeg.len() as u64;
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        if let Some(why) = self.broken.take() { return Err(why); }
        let shape = self.shape.ok_or("There were no pictures.")?;
        self.pictures.sort_unstable_by_key(|p| p.at);
        let mut finish = || {
            self.out.write_all(&index(&self.pictures, shape))?;
            self.out.seek(SeekFrom::Start(KIND + 8))?;
            self.out.write_all(&(self.at - KIND).to_be_bytes())?;
            self.out.flush()
        };
        finish().map_err(|e: io::Error| e.to_string())
    }
}

fn convert(from: &Path, to: &Path) -> bool {
    let run = |tool: &str, args: &[&std::ffi::OsStr]| Command::new(tool).args(args)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    let s = std::ffi::OsStr::new;
    (cfg!(target_os = "macos") && run("/usr/bin/avconvert",
        &[s("--source"), from.as_os_str(), s("--output"), to.as_os_str(), s("--preset"), s("PresetHighestQuality"), s("--replace")]))
        || run("ffmpeg", &[s("-y"), s("-i"), from.as_os_str(), s("-c:v"), s("libx264"), s("-crf"), s("18"), s("-pix_fmt"), s("yuv420p"), to.as_os_str()])
}

fn develop(width: u32, height: u32, pixels: Vec<u8>) -> io::Result<(Vec<u8>, (u32, u32))> {
    let picture = image::RgbaImage::from_raw(width, height, pixels).ok_or_else(|| io::Error::other("A picture came in pieces."))?;
    // Films want even sides.
    let shape = if width > WIDEST {
        (WIDEST, (height * WIDEST / width) & !1)
    } else {
        (width & !1, height & !1)
    };
    let picture = if shape == (width, height) { picture } else { image::imageops::thumbnail(&picture, shape.0, shape.1) };
    let picture = image::DynamicImage::ImageRgba8(picture).into_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(&picture).map_err(io::Error::other)?;
    Ok((jpeg, shape))
}

fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(body);
    out
}

/// Numbers one after the other, as QuickTime wants them.
macro_rules! fields { ($($n:expr),* $(,)?) => {{ let mut b = Vec::new(); $(b.extend(($n).to_be_bytes());)* b }} }

fn index(pictures: &[Picture], (width, height): (u32, u32)) -> Vec<u8> {
    let count = pictures.len() as u32;
    let tick = |p: &Picture| (p.at.as_secs_f64() * f64::from(RATE)).round() as u32;
    // Each stays until the next one comes.
    let stays: Vec<u32> = pictures.windows(2).map(|w| (tick(&w[1]) - tick(&w[0])).max(1)).chain([RATE / 60]).collect();
    let whole: u32 = stays.iter().sum();
    let unity: Vec<u8> = [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000].iter().flat_map(|n| n.to_be_bytes()).collect();
    let mvhd = atom(b"mvhd", &[fields!(0u32, 0u32, 0u32, RATE, whole, 0x10000u32, 0x0100u16, 0u16, 0u64), unity.clone(), vec![0; 24], fields!(2u32)].concat());
    let tkhd = atom(b"tkhd", &[fields!(0xfu32, 0u32, 0u32, 1u32, 0u32, whole, 0u64, 0u16, 0u16, 0u16, 0u16), unity, fields!(width << 16, height << 16)].concat());
    let mdhd = atom(b"mdhd", &fields!(0u32, 0u32, 0u32, RATE, whole, 0u16, 0u16));
    let hdlr = |of: &[u8; 4], kind: &[u8; 4]| atom(b"hdlr", &[fields!(0u32), of.to_vec(), kind.to_vec(), vec![0; 13]].concat());
    let vmhd = atom(b"vmhd", &fields!(1u32, 0x40u16, 0x8000u16, 0x8000u16, 0x8000u16));
    let dinf = atom(b"dinf", &atom(b"dref", &[fields!(0u32, 1u32), atom(b"url ", &fields!(1u32))].concat()));
    let mut name = [0u8; 32];
    name[..13].copy_from_slice(b"\x0cPhoto - JPEG");
    let look = atom(b"jpeg", &[fields!(0u32, 0u16, 1u16, 0u32, 0u32, 512u32, 512u32, width as u16, height as u16, 72u32 << 16, 72u32 << 16, 0u32, 1u16), name.to_vec(), fields!(24u16, -1i16)].concat());
    let stsd = atom(b"stsd", &[fields!(0u32, 1u32), look].concat());
    let stts = atom(b"stts", &[fields!(0u32, count), stays.iter().flat_map(|n| fields!(1u32, *n)).collect()].concat());
    let stsc = atom(b"stsc", &fields!(0u32, 1u32, 1u32, 1u32, 1u32));
    let stsz = atom(b"stsz", &[fields!(0u32, 0u32, count), pictures.iter().flat_map(|p| p.size.to_be_bytes()).collect()].concat());
    let co64 = atom(b"co64", &[fields!(0u32, count), pictures.iter().flat_map(|p| p.place.to_be_bytes()).collect()].concat());
    let stbl = atom(b"stbl", &[stsd, stts, stsc, stsz, co64].concat());
    let minf = atom(b"minf", &[vmhd, hdlr(b"dhlr", b"url "), dinf, stbl].concat());
    let mdia = atom(b"mdia", &[mdhd, hdlr(b"mhlr", b"vide"), minf].concat());
    atom(b"moov", &[mvhd, atom(b"trak", &[tkhd, mdia].concat())].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_holds_every_picture_and_says_where() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("film.mov");
        let mut film = Film::at(path.clone()).unwrap();
        for i in 0..5u8 {
            film.last = None;
            film.next().unwrap()(64, 48, [i * 50, 80, 120, 255].repeat(64 * 48));
        }
        crate::lock_or_recover(&film.reel).close().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mut at = 0;
        let mut kinds = Vec::new();
        while at < bytes.len() {
            let mut size = u64::from(u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()));
            if size == 1 { size = u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap()); }
            kinds.push(String::from_utf8_lossy(&bytes[at + 4..at + 8]).into_owned());
            at += size as usize;
        }
        assert_eq!((kinds.join(" "), at), ("ftyp mdat moov".into(), bytes.len()));
        let reel = crate::lock_or_recover(&film.reel);
        assert!(reel.pictures.iter().all(|p| bytes[p.place as usize..].starts_with(&[0xff, 0xd8, 0xff])));
        assert_eq!(bytes.windows(3).filter(|w| *w == [0xff, 0xd8, 0xff]).count(), 5);
    }
}
