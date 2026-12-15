//! The Glass clips, embedded. Rendered by `tools/sounds` (mono, 48 kHz, 16-bit, peak -18 dBFS).

/// One embedded clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    /// File stem, e.g. `select` or `wood-drop`.
    pub name: &'static str,
    /// A whole WAV file.
    pub wav: &'static [u8],
}

impl Clip {
    /// The 16-bit mono samples (after the 44-byte header the renderer writes).
    pub fn samples(&self) -> impl Iterator<Item = i16> + '_ {
        self.wav.get(44..).unwrap_or_default().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]))
    }

    /// The clip as a WAV file with every sample scaled by `gain` (0..=1).
    pub fn scaled(&self, gain: f32) -> Vec<u8> {
        let g = gain.clamp(0.0, 1.0);
        let mut out = self.wav.get(..44).unwrap_or_default().to_vec();
        out.extend(self.samples().flat_map(|s| ((f32::from(s) * g).round() as i16).to_le_bytes()));
        out
    }
}

/// Sample rate of every clip.
pub const RATE: u32 = 48_000;

const ALL: &[(&str, &[u8])] = &[
    ("open", include_bytes!("../../../../assets/sounds/glass/open.wav")),
    ("close", include_bytes!("../../../../assets/sounds/glass/close.wav")),
    ("tick", include_bytes!("../../../../assets/sounds/glass/tick.wav")),
    ("tick-0", include_bytes!("../../../../assets/sounds/glass/tick-0.wav")),
    ("tick-1", include_bytes!("../../../../assets/sounds/glass/tick-1.wav")),
    ("tick-2", include_bytes!("../../../../assets/sounds/glass/tick-2.wav")),
    ("tick-3", include_bytes!("../../../../assets/sounds/glass/tick-3.wav")),
    ("tick-4", include_bytes!("../../../../assets/sounds/glass/tick-4.wav")),
    ("tick-5", include_bytes!("../../../../assets/sounds/glass/tick-5.wav")),
    ("nav", include_bytes!("../../../../assets/sounds/glass/nav.wav")),
    ("select", include_bytes!("../../../../assets/sounds/glass/select.wav")),
    ("sub", include_bytes!("../../../../assets/sounds/glass/sub.wav")),
    ("nope", include_bytes!("../../../../assets/sounds/glass/nope.wav")),
    ("success", include_bytes!("../../../../assets/sounds/glass/success.wav")),
    ("error", include_bytes!("../../../../assets/sounds/glass/error.wav")),
    ("none", include_bytes!("../../../../assets/sounds/glass/none.wav")),
    ("pop", include_bytes!("../../../../assets/sounds/glass/pop.wav")),
    ("dip", include_bytes!("../../../../assets/sounds/glass/dip.wav")),
    ("arm", include_bytes!("../../../../assets/sounds/glass/arm.wav")),
    ("capture", include_bytes!("../../../../assets/sounds/glass/capture.wav")),
    ("detect", include_bytes!("../../../../assets/sounds/glass/detect.wav")),
    ("go", include_bytes!("../../../../assets/sounds/glass/go.wav")),
    ("undo", include_bytes!("../../../../assets/sounds/glass/undo.wav")),
    ("copy", include_bytes!("../../../../assets/sounds/glass/copy.wav")),
    ("synced", include_bytes!("../../../../assets/sounds/glass/synced.wav")),
    ("received", include_bytes!("../../../../assets/sounds/glass/received.wav")),
    ("pin", include_bytes!("../../../../assets/sounds/glass/pin.wav")),
    ("del", include_bytes!("../../../../assets/sounds/glass/del.wav")),
    ("paired", include_bytes!("../../../../assets/sounds/glass/paired.wav")),
    ("switch-on", include_bytes!("../../../../assets/sounds/glass/switch-on.wav")),
    ("switch-off", include_bytes!("../../../../assets/sounds/glass/switch-off.wav")),
    ("sweep", include_bytes!("../../../../assets/sounds/glass/sweep.wav")),
    ("snip", include_bytes!("../../../../assets/sounds/glass/snip.wav")),
    ("notify", include_bytes!("../../../../assets/sounds/glass/notify.wav")),
    ("wood-show", include_bytes!("../../../../assets/sounds/glass/wood-show.wav")),
    ("wood-wake", include_bytes!("../../../../assets/sounds/glass/wood-wake.wav")),
    ("wood-drop", include_bytes!("../../../../assets/sounds/glass/wood-drop.wav")),
    ("wood-stack", include_bytes!("../../../../assets/sounds/glass/wood-stack.wav")),
    ("wood-lift", include_bytes!("../../../../assets/sounds/glass/wood-lift.wav")),
    ("wood-out", include_bytes!("../../../../assets/sounds/glass/wood-out.wav")),
    ("wood-clear", include_bytes!("../../../../assets/sounds/glass/wood-clear.wav")),
];

/// The clip with this name.
pub fn clip(name: &str) -> Option<Clip> {
    ALL.iter().find(|(n, _)| *n == name).map(|&(name, wav)| Clip { name, wav })
}

/// Every clip.
pub fn all() -> impl Iterator<Item = Clip> {
    ALL.iter().map(|&(name, wav)| Clip { name, wav })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_clip_is_mono_48k_16bit() {
        let mut n = 0;
        for c in super::all() {
            assert_eq!(&c.wav[..4], b"RIFF", "{}", c.name);
            assert_eq!(u16::from_le_bytes([c.wav[22], c.wav[23]]), 1, "{}", c.name);
            assert_eq!(u32::from_le_bytes([c.wav[24], c.wav[25], c.wav[26], c.wav[27]]), super::RATE);
            n += 1;
        }
        assert_eq!(n, 41);
        let half = super::clip("select").unwrap().scaled(0.5);
        assert_eq!(half.len(), super::clip("select").unwrap().wav.len());
    }
}
