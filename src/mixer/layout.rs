use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Layout {
    #[default]
    Auto,
    Stereo,
    Surround51,
    Surround71,
}
impl Layout {
    pub fn width(self, physical: u16) -> usize {
        match self {
            Self::Stereo => 2,
            Self::Surround51 => 6,
            Self::Surround71 => 8,
            Self::Auto => match physical {
                6 => 6,
                8 => 8,
                _ => 2,
            },
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Stereo => "Stereo",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
        }
    }
}
pub fn name(n: usize) -> &'static str {
    match n {
        6 => "5.1",
        8 => "7.1",
        _ => "Stereo",
    }
}
// Windows speaker order FL FR FC LFE BL BR SL SR. Keep stereo at the front.
// Map the single surround pair to the sides on a 7.1 endpoint.
pub fn map(src: &[f32], dest: usize) -> [f32; 8] {
    let mut out = [0.; 8];
    match (src.len(), dest) {
        (1, _) => {
            out[0] = src[0];
            out[1] = src[0];
        }
        (6, 8) => {
            out[..4].copy_from_slice(&src[..4]);
            out[6..].copy_from_slice(&src[4..]);
        }
        (8, 6) => {
            out[..4].copy_from_slice(&src[..4]);
            for i in 4..6 {
                out[i] = (src[i] + src[i + 2]) * std::f32::consts::FRAC_1_SQRT_2;
            }
        }
        (6 | 8, n) if n != 6 && n != 8 => {
            for i in 0..2 {
                out[i] = src[i]
                    + 0.70710677
                        * (src[2] + src[4 + i] + src.get(6 + i).copied().unwrap_or_default())
                    + 0.5 * src[3];
            }
        }
        (n, _) => out[..n].copy_from_slice(src),
    }
    out
}
#[test]
fn matching_and_manual() {
    for n in [1, 2, 4, 6, 8, 12] {
        assert_eq!(
            Layout::Auto.width(n),
            if matches!(n, 6 | 8) { n as usize } else { 2 }
        );
        assert_eq!(Layout::Stereo.width(n), 2);
        assert_eq!(Layout::Surround51.width(n), 6);
        assert_eq!(Layout::Surround71.width(n), 8);
    }
    let old: super::voice::Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.layout, Layout::Auto);
}
#[test]
fn speaker_order_and_fold() {
    for n in [2, 6, 8] {
        for c in 0..n {
            let mut frame = [0.; 8];
            frame[c] = 1.;
            assert_eq!(map(&frame[..n], n), frame);
            for dst in [2, 6, 8] {
                let mapped = map(&frame[..n], dst);
                assert!(mapped[..dst].iter().any(|&v| v > 0.));
                assert!(mapped[dst..].iter().all(|&v| v == 0.));
            }
        }
    }
    assert_eq!(
        map(&[1., 2., 3., 4., 5., 6.], 8),
        [1., 2., 3., 4., 0., 0., 5., 6.]
    );
}
