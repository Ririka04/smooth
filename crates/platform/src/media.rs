//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;
use windows_future::{AsyncStatus, IAsyncOperation};

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// Its place among all that offer something to play, and how many these are.
    pub source: Option<usize>,
    pub sources: usize,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek)
            && (self.source, self.sources) == (o.source, o.sources)
            && (self.now() - o.now()).abs() < 1.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Follow the one in this place.
    Source(usize),
    Players,
    Preview(u64, Button),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

/// What Windows announced since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct News {
    sessions: bool,
    players: bool,
    song: bool,
}
/// Players announce every change several times over, and Windows does it on threads of its own that are still busy with the session
/// when the first word arrives. So let it finish before asking the same session about it.
const SETTLE: Duration = Duration::from_millis(15);
const META_TIMEOUT: Duration = Duration::from_millis(800);
const IO_TIMEOUT: Duration = Duration::from_secs(3);
const META_BACKOFF: Duration = Duration::from_secs(3);
const CONFIRM_AFTER: Duration = Duration::from_millis(600);
const ART_RETRY_DELAY: Duration = Duration::from_millis(600);
const ART_RETRIES: u8 = 2;

/// All the news of a moment, up to the first thing the user wants, which does not wait.
fn gather(first: Cmd, rx: &Receiver<Cmd>) -> (News, Option<Cmd>) {
    let (mut news, mut next, until) = (News::default(), first, Instant::now() + SETTLE);
    loop {
        match next {
            Cmd::Sessions => news.sessions = true,
            Cmd::Players => news.players = true,
            Cmd::Song => news.song = true,
            Cmd::Changed => {}
            wish => return (news, Some(wish)),
        }
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => next = c,
            Err(_) => return (news, None),
        }
    }
}

/// The answer of a player or of Windows. One that hangs must not keep this thread for ever.
fn answer_within<T: RuntimeType + 'static>(asked: Result<IAsyncOperation<T>>, timeout: Duration) -> Result<T> {
    let (asked, until) = (asked?, Instant::now() + timeout);
    while asked.Status()? == AsyncStatus::Started {
        if Instant::now() > until {
            let _ = asked.Cancel();
            return Err(Error::from_hresult(windows::Win32::Foundation::E_ABORT));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    asked.GetResults()
}
fn answer<T: RuntimeType + 'static>(asked: Result<IAsyncOperation<T>>) -> Result<T> {
    answer_within(asked, IO_TIMEOUT)
}
/// Windows refuses while players come and go. Without another try there would be no music until the next start.
fn manager() -> Option<Manager> {
    [0, 1, 2, 5, 15, 60, 300].into_iter().find_map(|wait| {
        std::thread::sleep(Duration::from_secs(wait));
        answer(Manager::RequestAsync()).ok()
    })
}

const TICKS: f64 = 1e7;

type ArtSig = (usize, u64);

fn art_sig(bytes: &[u8]) -> ArtSig {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    (bytes.len(), h)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArtDecision {
    Decode(ArtSig),
    Keep,
    KeepPrev(ArtSig),
    Clear,
    Retry,
}

fn decide_art(read: Option<ArtSig>, current: Option<ArtSig>, prev: Option<ArtSig>, settled: bool) -> ArtDecision {
    match read {
        None => {
            if !settled {
                ArtDecision::Retry
            } else if current.is_none() {
                ArtDecision::Clear
            } else {
                ArtDecision::Keep
            }
        }
        Some(sig) if current == Some(sig) => ArtDecision::Keep,
        Some(sig) if prev == Some(sig) => {
            if settled {
                ArtDecision::KeepPrev(sig)
            } else {
                ArtDecision::Retry
            }
        }
        Some(sig) => ArtDecision::Decode(sig),
    }
}

fn cover_bytes(r: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let s = answer(r.OpenReadAsync()).ok()?;
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    // Some players do not know the size beforehand, or hand it over in pieces.
    let mut b = vec![];
    loop {
        let (at, n) = (b.len(), answer::<u32>(rd.LoadAsync(1 << 16).and_then(|a| a.cast())).ok()? as usize);
        if n == 0 {
            return (!b.is_empty()).then_some(b);
        }
        if at + n > 20_000_000 {
            return None;
        }
        b.resize(at + n, 0);
        rd.ReadBytes(&mut b[at..]).ok()?;
    }
}

enum InitialThumb {
    None,
    Ref(AgileReference<IRandomAccessStreamReference>),
    Refetch,
}

struct CoverJob {
    seq: u64,
    session: Session,
    key: (String, String),
    initial: InitialThumb,
    current_sig: Option<ArtSig>,
    prev_sig: Option<ArtSig>,
}

enum CoverOutcome {
    Set(Arc<Pixels>, ArtSig),
    KeepPrev(ArtSig),
    Clear,
}

struct CoverDone {
    seq: u64,
    outcome: CoverOutcome,
}

fn spawn_cover_worker(own: Sender<Cmd>, out: Arc<Mutex<Option<CoverDone>>>) -> Sender<CoverJob> {
    let (tx, rx) = channel::<CoverJob>();
    crate::util::thread("media-cover", move || {
        let mut pending: Option<CoverJob> = None;
        loop {
            let mut job = match pending.take() {
                Some(j) => j,
                None => match rx.recv() {
                    Ok(j) => j,
                    Err(_) => return,
                },
            };
            while let Ok(newer) = rx.try_recv() {
                job = newer;
            }
            let mut initial = std::mem::replace(&mut job.initial, InitialThumb::None);
            for attempt in 0..=ART_RETRIES {
                if let Ok(newer) = rx.try_recv() {
                    pending = Some(newer);
                    break;
                }
                let thumb = match (attempt, std::mem::replace(&mut initial, InitialThumb::None)) {
                    (0, InitialThumb::None) => None,
                    (0, InitialThumb::Ref(r)) => r.resolve().ok(),
                    _ => match answer(job.session.TryGetMediaPropertiesAsync()) {
                        Ok(p) => {
                            let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                            let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                            if (title, artist) != job.key {
                                break;
                            }
                            p.Thumbnail().ok()
                        }
                        Err(_) => None,
                    },
                };
                let raw = thumb.as_ref().and_then(cover_bytes);
                let settled = attempt >= ART_RETRIES;
                match decide_art(raw.as_deref().map(art_sig), job.current_sig, job.prev_sig, settled) {
                    ArtDecision::Keep => break,
                    ArtDecision::KeepPrev(sig) => {
                        *out.lock().unwrap() = Some(CoverDone { seq: job.seq, outcome: CoverOutcome::KeepPrev(sig) });
                        let _ = own.send(Cmd::Changed);
                        break;
                    }
                    ArtDecision::Clear => {
                        *out.lock().unwrap() = Some(CoverDone { seq: job.seq, outcome: CoverOutcome::Clear });
                        let _ = own.send(Cmd::Changed);
                        break;
                    }
                    ArtDecision::Decode(sig) => {
                        if let Some(px) = raw.as_deref().and_then(|b| image::decode(b, 400).ok()) {
                            *out.lock().unwrap() = Some(CoverDone { seq: job.seq, outcome: CoverOutcome::Set(Arc::new(px), sig) });
                            let _ = own.send(Cmd::Changed);
                            break;
                        }
                        if settled {
                            if job.current_sig.is_none() {
                                *out.lock().unwrap() = Some(CoverDone { seq: job.seq, outcome: CoverOutcome::Clear });
                                let _ = own.send(Cmd::Changed);
                            }
                            break;
                        }
                    }
                    ArtDecision::Retry => {}
                }
                if !settled {
                    match rx.recv_timeout(ART_RETRY_DELAY) {
                        Ok(newer) => {
                            pending = Some(newer);
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        }
    });
    tx
}

static QUIET: Mutex<Vec<String>> = Mutex::new(vec![]);
/// These players only come up when no other one plays. `Cmd::Sessions` makes it count at once.
pub fn quiet(players: &[String]) {
    *QUIET.lock().unwrap() = players.to_vec();
}
/// Whose music to follow. Windows says who is `current`; if that is a quiet one, whoever plays comes first, or the one `before`.
fn follow<'a>(current: &'a str, before: &'a str, players: &'a [Player], quiet: &[String]) -> &'a str {
    let loud = |p: &&Player| !quiet.contains(&p.app);
    if !quiet.iter().any(|q| q == current) {
        return current;
    }
    let plays = players.iter().filter(loud).find(|p| p.playing);
    plays.or_else(|| players.iter().filter(loud).find(|p| p.app == before)).map_or(current, |p| &p.app)
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn name(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}
/// The place of a player among all of them. Windows may hand out another object for the same one; then its name tells, if it is
/// the only one of that name. A browser can have several.
fn place<T: PartialEq>(all: &[T], one: &T, app: &str, name: impl Fn(&T) -> String) -> Option<usize> {
    all.iter().position(|x| x == one).or_else(|| {
        let mut same = (0..all.len()).filter(|i| name(&all[*i]) == app);
        same.next().filter(|_| same.next().is_none())
    })
}

fn same_watch<T: PartialEq>(all: &[T], watched: &T, chosen: &T, watched_app: &str, chosen_app: &str, news_sessions: bool, turn: bool, name: impl Fn(&T) -> String) -> bool {
    if watched == chosen {
        return true;
    }
    if !news_sessions && !turn && chosen_app == watched_app {
        return true;
    }
    !turn && all.iter().any(|s| s == watched) && place(all, watched, watched_app, &name).is_some_and(|i| place(all, chosen, chosen_app, &name) == Some(i))
}

fn timeline_suggests_new_song(prev: Option<&Track>, position: f64, duration: f64) -> bool {
    let Some(prev) = prev else { return true };
    if (prev.duration - duration).abs() > 1.0 {
        return true;
    }
    prev.now() > 3.0 && position < 2.0
}

fn timeline_pos_dur(t: &GlobalSystemMediaTransportControlsSessionTimelineProperties, playing: bool) -> Result<(f64, f64)> {
    let start = t.StartTime()?.Duration as f64 / TICKS;
    let end = (t.EndTime()?.Duration as f64 / TICKS - start).max(0.0);
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    let pos = ((t.Position()?.Duration as f64 / TICKS - start) + age).max(0.0);
    Ok((pos, end))
}

fn toggle_session(s: &Session) -> Result<()> {
    let info = s.GetPlaybackInfo()?;
    let c = info.Controls()?;
    if c.IsPlayPauseToggleEnabled()? {
        s.TryTogglePlayPauseAsync().map(|_| ())
    } else if info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
        if c.IsPauseEnabled()? {
            s.TryPauseAsync().map(|_| ())
        } else {
            Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL))
        }
    } else if c.IsPlayEnabled()? {
        s.TryPlayAsync().map(|_| ())
    } else {
        Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL))
    }
}

fn seek_session(s: &Session, seconds: f64) -> Result<()> {
    let start = s.GetTimelineProperties().and_then(|tl| tl.StartTime()).map(|d| d.Duration).unwrap_or(0);
    s.TryChangePlaybackPositionAsync(start + (seconds.max(0.0) * TICKS) as i64).map(|_| ())
}

fn read(s: &Session, song: &(String, String, Option<Arc<Pixels>>), all: &[Session]) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let (position, duration) = timeline_pos_dur(&t, playing)?;
    Ok(Track {
        app: name(s),
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        playing,
        position,
        duration,
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && duration > 0.0,
        source: place(all, s, &name(s), name),
        sources: all.len(),
    })
}

pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Some(m) = manager() else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let cover_done: Arc<Mutex<Option<CoverDone>>> = Arc::new(Mutex::new(None));
        let cover_tx = spawn_cover_worker(own.clone(), cover_done.clone());
        let mut watch: Option<Watch> = None;
        let mut picked: Option<(Session, String)> = None;
        let mut song = (String::new(), String::new(), None);
        let mut cover_seq: u64 = 0;
        let mut song_art_sig: Option<ArtSig> = None;
        let mut prev_art_sig: Option<ArtSig> = None;
        let mut art_settled = false;
        let mut art_pending = false;
        let mut meta_backoff_until: Option<Instant> = None;
        let mut confirm_at: Option<Instant> = None;
        let mut pending_toggle = false;
        let mut force_post = false;
        let mut confirm_due = false;
        let mut last: Option<Track> = None;
        let (mut news, mut wish) = (News { sessions: true, ..Default::default() }, None);
        let mut transports = Vec::new();
        let mut players = Vec::new();
        let mut sequence = 0;
        let mut all: Vec<Session> = vec![];
        loop {
            if let Some(done) = cover_done.lock().unwrap().take() {
                if done.seq == cover_seq {
                    art_pending = false;
                    art_settled = true;
                    match done.outcome {
                        CoverOutcome::Set(px, sig) => {
                            song.2 = Some(px);
                            song_art_sig = Some(sig);
                            prev_art_sig = None;
                        }
                        CoverOutcome::KeepPrev(sig) => {
                            song_art_sig = Some(sig);
                            prev_art_sig = None;
                        }
                        CoverOutcome::Clear => {
                            song.2 = None;
                            song_art_sig = None;
                            prev_art_sig = None;
                        }
                    }
                }
            }
            if news.sessions {
                all = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                // Windows also says so when only the current player changes: a session that is still there keeps its key
                // and its subscription. A stale preview click must never control a replacement session.
                let mut old = std::mem::take(&mut transports);
                transports = all
                    .iter()
                    .filter_map(|s| match old.iter().position(|t: &Transport| t.session == *s) {
                        Some(i) => Some(old.swap_remove(i)),
                        None => {
                            sequence += 1;
                            Transport::new(sequence, s.clone(), &own).ok()
                        }
                    })
                    .collect();
            }
            if let Some(Cmd::Preview(key, button)) = wish {
                if let Some(p) = transports.iter().find(|p| p.key == key) {
                    let _ = p.press(button);
                }
            }
            if news.sessions || news.players {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let other = match wish {
                Some(Cmd::Source(i)) => all.get(i).map(|s| (s.clone(), name(s))),
                _ => None,
            };
            let turn = other.is_some();
            picked = other.or(picked);
            let quiet = QUIET.lock().unwrap().clone();
            if news.sessions || turn || watch.is_none() || news.players && !quiet.is_empty() {
                let of = |app: &str| all.iter().find(|s| name(s) == app).cloned();
                let before = watch.as_ref().map(|w| name(&w.session)).unwrap_or_default();
                let chosen = picked.as_ref().and_then(|(s, app)| Some(all[place(&all, s, app, name)?].clone())).or_else(|| {
                    let current = m.GetCurrentSession().ok()?;
                    let id = name(&current);
                    let app = follow(&id, &before, &players, &quiet);
                    if app == id {
                        Some(place(&all, &current, &id, name).map(|i| all[i].clone()).unwrap_or(current))
                    } else {
                        of(app)
                    }
                });
                // Without news of sessions they are the ones they were, whatever object Windows hands out for them.
                let same = matches!(
                    (&watch, &chosen),
                    (Some(w), Some(c)) if same_watch(&all, &w.session, c, &before, &name(c), news.sessions, turn, name)
                );
                if !same {
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    cover_seq = cover_seq.wrapping_add(1);
                    meta_backoff_until = None;
                    confirm_at = None;
                    pending_toggle = false;
                    art_pending = false;
                    art_settled = false;
                    if watch.is_some() {
                        prev_art_sig = song_art_sig.or(prev_art_sig);
                        song_art_sig = None;
                        news.song = true;
                    } else {
                        song = Default::default();
                        song_art_sig = None;
                        prev_art_sig = None;
                    }
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                match wish {
                    Some(Cmd::Toggle) => {
                        if toggle_session(s).is_ok() {
                            confirm_at = Some(Instant::now() + CONFIRM_AFTER);
                            pending_toggle = true;
                        } else {
                            confirm_at = None;
                            pending_toggle = false;
                            force_post = true;
                        }
                    }
                    Some(Cmd::Next) => {
                        let _ = s.TrySkipNextAsync();
                        confirm_at = Some(Instant::now() + CONFIRM_AFTER);
                    }
                    Some(Cmd::Prev) => {
                        let _ = s.TrySkipPreviousAsync();
                        confirm_at = Some(Instant::now() + CONFIRM_AFTER);
                    }
                    Some(Cmd::Seek(t)) => {
                        let _ = seek_session(s, t);
                        confirm_at = Some(Instant::now() + CONFIRM_AFTER);
                    }
                    _ => {}
                }
                let timeline_new = s
                    .GetPlaybackInfo()
                    .and_then(|i| i.PlaybackStatus())
                    .ok()
                    .and_then(|st| {
                        let playing = st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                        let (pos, dur) = timeline_pos_dur(&s.GetTimelineProperties().ok()?, playing).ok()?;
                        Some(timeline_suggests_new_song(last.as_ref(), pos, dur))
                    })
                    .unwrap_or(false);
                let backed_off = meta_backoff_until.is_some_and(|until| Instant::now() < until);
                let want_meta = news.song || (!backed_off && (news.players || confirm_due || song.0.is_empty() || timeline_new));
                if want_meta {
                    match answer_within(s.TryGetMediaPropertiesAsync(), META_TIMEOUT) {
                        Ok(p) => {
                            meta_backoff_until = None;
                            let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                            let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                            let track_changed = song.0 != title || song.1 != artist;
                            if track_changed {
                                prev_art_sig = song_art_sig.or(prev_art_sig);
                                song_art_sig = None;
                                art_settled = false;
                                song.0 = title;
                                song.1 = artist;
                            }
                            if !song.0.is_empty() && (track_changed || news.song || (!art_settled && !art_pending)) {
                                cover_seq = cover_seq.wrapping_add(1);
                                if !art_settled {
                                    art_pending = true;
                                }
                                let initial = match p.Thumbnail() {
                                    Ok(t) => AgileReference::new(&t).map_or(InitialThumb::Refetch, InitialThumb::Ref),
                                    Err(_) => InitialThumb::None,
                                };
                                let _ =
                                    cover_tx.send(CoverJob { seq: cover_seq, session: s.clone(), key: (song.0.clone(), song.1.clone()), initial, current_sig: song_art_sig, prev_sig: prev_art_sig });
                            }
                        }
                        Err(_) => {
                            meta_backoff_until = Some(Instant::now() + META_BACKOFF);
                        }
                    }
                }
            } else {
                song = Default::default();
            }
            let now = watch.as_ref().and_then(|w| read(&w.session, &song, &all).ok()).filter(|t| !t.title.is_empty());
            let changed = now != last;
            if changed {
                confirm_at = None;
                pending_toggle = false;
            } else if confirm_due && pending_toggle {
                force_post = true;
                pending_toggle = false;
            }
            if changed || force_post {
                last = now.clone();
                post(now);
            }
            force_post = false;
            confirm_due = false;
            (news, wish) = match confirm_at {
                Some(deadline) => match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(c) => gather(c, &rx),
                    Err(RecvTimeoutError::Timeout) => {
                        confirm_at = None;
                        confirm_due = true;
                        (News::default(), None)
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match rx.recv() {
                    Ok(c) => gather(c, &rx),
                    Err(_) => break,
                },
            };
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_quiet_player_leaves_the_place_to_another() {
        let player = |app: &str, playing| Player { key: 0, app: app.into(), playing, can_play_pause: true, can_prev: true, can_next: true };
        let quiet = ["video".to_string()];
        let both = [player("video", true), player("songs", true)];
        assert_eq!(follow("video", "", &both, &[]), "video");
        assert_eq!(follow("video", "", &both, &quiet), "songs");
        assert_eq!(follow("songs", "", &both, &quiet), "songs");
        // Paused, it stays until something else plays.
        let paused = [player("video", true), player("songs", false), player("radio", false)];
        assert_eq!(follow("video", "songs", &paused, &quiet), "songs");
        assert_eq!(follow("video", "", &paused, &quiet), "video");
    }
    #[test]
    fn a_player_is_found_by_its_name_only_if_that_is_its_own() {
        let name = |s: &(i32, &str)| s.1.to_string();
        let all = [(1, "browser"), (2, "browser"), (3, "songs")];
        assert_eq!(place(&all, &(2, "browser"), "browser", name), Some(1));
        assert_eq!(place(&all, &(7, "songs"), "songs", name), Some(2));
        assert_eq!(place(&all, &(7, "browser"), "browser", name), None);
        assert_eq!(place(&all, &(7, "radio"), "radio", name), None);
    }
    #[test]
    fn news_come_together_and_wishes_at_once() {
        let (tx, rx) = channel();
        [Cmd::Players, Cmd::Changed, Cmd::Song, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Changed, &rx), (News { players: true, song: true, sessions: false }, None));
        [Cmd::Toggle, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Sessions, &rx), (News { sessions: true, ..Default::default() }, Some(Cmd::Toggle)));
        assert_eq!(rx.try_recv(), Ok(Cmd::Changed), "what came later is still there");
    }
    #[test]
    fn art_decision_avoids_stale_flash_and_duplicate_decode() {
        let a = art_sig(b"cover-a");
        let b = art_sig(b"cover-b");
        assert_eq!(decide_art(Some(a), Some(a), None, false), ArtDecision::Keep);
        assert_eq!(decide_art(Some(a), None, Some(a), false), ArtDecision::Retry);
        assert_eq!(decide_art(Some(a), None, Some(a), true), ArtDecision::KeepPrev(a));
        assert_eq!(decide_art(Some(b), None, Some(a), false), ArtDecision::Decode(b));
        assert_eq!(decide_art(None, None, Some(a), false), ArtDecision::Retry);
        assert_eq!(decide_art(None, None, Some(a), true), ArtDecision::Clear);
        assert_eq!(decide_art(None, Some(a), None, true), ArtDecision::Keep);
    }
    #[test]
    fn watch_stays_only_when_session_is_still_live() {
        let name = |s: &(i32, &str)| s.1.to_string();
        let all = [(1, "ytm"), (2, "browser")];
        // Different proxy for the same live unique session stays watched.
        assert!(same_watch(&all, &(1, "ytm"), &(9, "ytm"), "ytm", "ytm", true, false, name));
        // If the old session disappeared from `all`, we must re-subscribe to the replacement.
        assert!(!same_watch(&all, &(7, "ytm"), &(1, "ytm"), "ytm", "ytm", true, false, name));
        // Explicit player switch always updates.
        assert!(!same_watch(&all, &(1, "ytm"), &(9, "ytm"), "ytm", "ytm", true, true, name));
    }
    #[test]
    fn timeline_change_flags_new_song_without_false_positives() {
        let track = Track {
            app: "ytm".into(),
            title: "One".into(),
            artist: "Band".into(),
            cover: None,
            playing: true,
            position: 45.0,
            duration: 200.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
            source: Some(0),
            sources: 1,
        };
        assert!(!timeline_suggests_new_song(Some(&track), 46.0, 200.0));
        assert!(timeline_suggests_new_song(Some(&track), 0.2, 200.0));
        assert!(timeline_suggests_new_song(Some(&track), 46.0, 180.0));
        assert!(timeline_suggests_new_song(None, 0.0, 200.0));
    }
}
