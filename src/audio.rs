use crate::{model::Track, post, Event};
use anyhow::Result;
pub use windows::Storage::Streams::RandomAccessStreamReference as Thumbnail;
use windows::{
    core::{IInspectable, Interface, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler, Uri},
    Media::{Core::MediaSource, Playback::*},
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream},
};

pub fn thumbnail(bytes: &[u8]) -> Result<Thumbnail> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    Ok(Thumbnail::CreateFromStream(&stream)?)
}
pub struct Player {
    pub inner: MediaPlayer,
    pub loaded: bool,
    pending_seek: Option<u64>,
}
impl Player {
    pub fn new(volume: f64) -> Result<Self> {
        let p = MediaPlayer::new()?;
        p.SetAutoPlay(false)?;
        p.SetVolume(volume.clamp(0., 1.))?;
        p.MediaOpened(&TypedEventHandler::<MediaPlayer, IInspectable>::new(
            |_, _| {
                post(Event::State);
                Ok(())
            },
        ))?;
        p.MediaEnded(&TypedEventHandler::<MediaPlayer, IInspectable>::new(
            |_, _| {
                post(Event::Ended);
                Ok(())
            },
        ))?;
        p.MediaFailed(
            &TypedEventHandler::<MediaPlayer, MediaPlayerFailedEventArgs>::new(|_, e| {
                #[cfg(test)]
                if let Some(e) = e.as_ref() {
                    eprintln!(
                        "media error {:?} {:?} {:?}",
                        e.Error(),
                        e.ExtendedErrorCode(),
                        e.ErrorMessage()
                    );
                }
                let _ = e;
                post(Event::Failed);
                Ok(())
            }),
        )?;
        p.PlaybackSession()?
            .PlaybackStateChanged(
                &TypedEventHandler::<MediaPlaybackSession, IInspectable>::new(|_, _| {
                    post(Event::State);
                    Ok(())
                }),
            )?;
        if let Ok(c) = p.CommandManager() {
            let _ = c.NextReceived(&TypedEventHandler::<
                MediaPlaybackCommandManager,
                MediaPlaybackCommandManagerNextReceivedEventArgs,
            >::new(|_, a| {
                if let Some(a) = a.as_ref() {
                    a.SetHandled(true)?;
                }
                post(Event::Action("next"));
                Ok(())
            }));
            let _ = c.PreviousReceived(&TypedEventHandler::<
                MediaPlaybackCommandManager,
                MediaPlaybackCommandManagerPreviousReceivedEventArgs,
            >::new(|_, a| {
                if let Some(a) = a.as_ref() {
                    a.SetHandled(true)?;
                }
                post(Event::Action("prev"));
                Ok(())
            }));
            if let Ok(s) = p.SystemMediaTransportControls() {
                let _ = s.SetIsNextEnabled(true);
                let _ = s.SetIsPreviousEnabled(true);
            }
        }
        Ok(Self {
            inner: p,
            loaded: false,
            pending_seek: None,
        })
    }
    pub fn set_thumbnail(&self, pic: &Thumbnail) -> Result<()> {
        if self.loaded {
            let item: MediaPlaybackItem = self.inner.Source()?.cast()?;
            let props = item.GetDisplayProperties()?;
            props.SetThumbnail(pic)?;
            item.ApplyDisplayProperties(&props)?;
        }
        Ok(())
    }
    pub fn open(&mut self, url: &str, t: &Track, resume: u64) -> Result<()> {
        let source = if let Ok(path) = url::Url::parse(url)?.to_file_path() {
            let file = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(
                path.as_os_str(),
            ))?
            .get()?;
            MediaSource::CreateFromStorageFile(&file)?
        } else {
            MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(url))?)?
        };
        let item = MediaPlaybackItem::Create(&source)?;
        if let Ok(props) = item.GetDisplayProperties() {
            let _ = props.SetType(windows::Media::MediaPlaybackType::Music);
            if let Ok(meta) = props.MusicProperties() {
                let _ = meta.SetTitle(&HSTRING::from(&t.title));
                let _ = meta.SetArtist(&HSTRING::from(&t.artist));
                let _ = meta.SetAlbumTitle(&HSTRING::from(&t.album));
            }
            let _ = item.ApplyDisplayProperties(&props);
        }
        self.inner.SetSource(&item)?;
        self.loaded = true;
        self.pending_seek = (resume > 0).then_some(resume);
        self.inner.Play()?;
        Ok(())
    }
    pub fn stop(&mut self) {
        if self.loaded {
            let _ = self.inner.Pause();
            let _ = self.inner.SetSource(None::<&IMediaPlaybackSource>);
            self.loaded = false;
            self.pending_seek = None;
        }
    }
    pub fn running(&self) -> bool {
        self.loaded
            && self
                .inner
                .PlaybackSession()
                .and_then(|s| s.PlaybackState())
                .is_ok_and(|v| {
                    matches!(
                        v,
                        MediaPlaybackState::Playing
                            | MediaPlaybackState::Opening
                            | MediaPlaybackState::Buffering
                    )
                })
    }
    pub fn time(&self) -> (u64, u64) {
        if self.loaded {
            if let Ok(s) = self.inner.PlaybackSession() {
                let ms = |t: windows::core::Result<TimeSpan>| {
                    t.map_or(0, |v| (v.Duration.max(0) / 10000) as u64)
                };
                return (
                    self.pending_seek.unwrap_or_else(|| ms(s.Position())),
                    ms(s.NaturalDuration()),
                );
            }
        }
        (0, 0)
    }
    pub fn resume_when_ready(&mut self) -> Result<()> {
        if let Some(ms) = self.pending_seek {
            let duration = self.time().1;
            if duration != 0 {
                self.seek(if ms >= duration { 0 } else { ms })?;
            }
        }
        Ok(())
    }
    pub fn seek(&mut self, millis: u64) -> Result<()> {
        let max = self.time().1;
        self.pending_seek = None;
        if max > 0 {
            self.inner.PlaybackSession()?.SetPosition(TimeSpan {
                Duration: millis.min(max) as i64 * 10000,
            })?;
        } else if self.loaded {
            self.pending_seek = Some(millis);
        }
        Ok(())
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
        let _ = self.inner.Close();
    }
}
