//! What is playing, in any program that tells Windows about it: Spotify, players, browsers.

use crate::{WM_MEDIA, canvas::Image};
use std::{
    sync::{Arc, Mutex, mpsc::*},
    time::{Duration, Instant},
};
use windows::{
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::{
        Foundation::*,
        Graphics::Imaging::*,
        System::{Com::*, WinRT::CreateStreamOverRandomAccessStream},
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::*,
};

/// Programs send several events for one change. This joins them.
const SETTLE: Duration = Duration::from_millis(150);
/// Enough for the largest cover on a screen at 200%.
const COVER: u32 = 416;

#[derive(Clone, Default)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Whether the program accepts these commands now.
    pub previous: bool,
    pub next: bool,
    pub cover: Option<Arc<Image>>,
}

pub enum Event {
    /// Another program is the current one.
    Session,
    /// The current one has something new.
    Changed,
    /// The user pressed previous (0), play or pause (1), or next (2).
    Press(usize),
}

static TRACK: Mutex<Option<Track>> = Mutex::new(None);

/// What WM_MEDIA announced last.
pub fn track() -> Option<Track> {
    TRACK.lock().unwrap().clone()
}

/// Posts WM_MEDIA to `hwnd` for each change. The result takes the buttons that the user presses.
pub fn listen(hwnd: HWND) -> Sender<Event> {
    let (sender, events) = channel();
    let (hwnd, notify) = (hwnd.0 as isize, sender.clone());
    std::thread::spawn(move || _ = watch(HWND(hwnd as _), notify, events));
    sender
}

fn watch(hwnd: HWND, notify: Sender<Event>, events: Receiver<Event>) -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let manager = Manager::RequestAsync()?.join()?;
    let sender = notify.clone();
    manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        _ = sender.send(Event::Session);
        Ok(())
    }))?;
    let mut current: Option<(Session, [i64; 2])> = None;
    let mut stale = true;
    loop {
        if stale {
            if let Some((session, [properties, playback])) = current.take() {
                _ = session.RemoveMediaPropertiesChanged(properties);
                _ = session.RemovePlaybackInfoChanged(playback);
            }
            // The program may close at any moment, and then an event follows.
            current = manager.GetCurrentSession().and_then(|session| follow(session, &notify)).ok();
            stale = false;
        }
        *TRACK.lock().unwrap() = current.as_ref().and_then(|(session, _)| read(session).ok());
        unsafe { PostMessageW(Some(hwnd), WM_MEDIA, WPARAM(0), LPARAM(0))? };

        let Ok(mut event) = events.recv() else { return Ok(()) };
        let settled = Instant::now() + SETTLE;
        loop {
            match (event, &current) {
                (Event::Session, _) => stale = true,
                (Event::Press(0), Some((session, _))) => _ = session.TrySkipPreviousAsync(),
                (Event::Press(1), Some((session, _))) => _ = session.TryTogglePlayPauseAsync(),
                (Event::Press(_), Some((session, _))) => _ = session.TrySkipNextAsync(),
                _ => {}
            }
            match events.recv_timeout(settled.saturating_duration_since(Instant::now())) {
                Ok(next) => event = next,
                Err(_) => break,
            }
        }
    }
}

fn follow(session: Session, notify: &Sender<Event>) -> Result<(Session, [i64; 2])> {
    let (properties, playback) = (notify.clone(), notify.clone());
    let tokens = [
        session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            _ = properties.send(Event::Changed);
            Ok(())
        }))?,
        session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            _ = playback.send(Event::Changed);
            Ok(())
        }))?,
    ];
    Ok((session, tokens))
}

fn read(session: &Session) -> Result<Track> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let playback = session.GetPlaybackInfo()?;
    let controls = playback.Controls()?;
    let title = properties.Title()?.to_string_lossy();
    if title.is_empty() {
        // Between two tracks.
        return Err(E_FAIL.into());
    }
    Ok(Track {
        title,
        artist: properties.Artist()?.to_string_lossy(),
        playing: playback.PlaybackStatus()? == Status::Playing,
        previous: controls.IsPreviousEnabled()?,
        next: controls.IsNextEnabled()?,
        cover: cover(&properties).ok().map(Arc::new),
    })
}

/// The square in the middle of the picture.
fn cover(properties: &Properties) -> Result<Image> {
    let stream = properties.Thumbnail()?.OpenReadAsync()?.join()?;
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let side = width.min(height);
        let square = factory.CreateBitmapClipper()?;
        let (x, y) = ((width - side) / 2, (height - side) / 2);
        square.Initialize(
            &frame, &WICRect { X: x as i32, Y: y as i32, Width: side as i32, Height: side as i32 },
        )?;
        let side = side.min(COVER);
        let scaled = factory.CreateBitmapScaler()?;
        scaled.Initialize(&square, side, side, WICBitmapInterpolationModeFant)?;
        let converted = factory.CreateFormatConverter()?;
        converted.Initialize(
            &scaled, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; (side * side * 4) as usize];
        converted.CopyPixels(std::ptr::null(), side * 4, &mut pixels)?;
        Ok(Image::new(side as usize, pixels))
    }
}
