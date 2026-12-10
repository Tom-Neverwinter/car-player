//! Track metadata: what decoders read and encoders write.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub composer: String,
    /// Unsynced or LRC lyrics from the tags, as written.
    pub lyrics: String,
    pub year: u32,
    pub track: u32,
    pub disc: u32,
    /// ReplayGain in dB, and peaks (linear), when tagged.
    pub rg_track: Option<f32>,
    pub rg_album: Option<f32>,
    pub rg_track_peak: Option<f32>,
    pub rg_album_peak: Option<f32>,
    /// `iTunSMPB` MP4/M4A gapless encoder delay (samples) and valid sample count, when tagged.
    pub gapless_lead: u32,
    pub gapless_valid: Option<u64>,
}
