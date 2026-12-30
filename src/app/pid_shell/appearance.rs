//! Desktop surfaces. Keep the generated design table, drawing colours and export palette independent.
use super::local_settings::{LocalFile, Profile};
use crate::ui::style::pid_tokens::{ColorToken, PidTheme};
use iced::{widget::container, Background, Border, Color, Degrees};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Preference {
    // Read legacy light choices without mutating preferences during startup.
    #[serde(alias = "light", alias = "solid")]
    Gradient,
    Dark,
}

impl Profile for Preference {
    const FILENAME: &'static str = "appearance.json";
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug, Default)]
pub(super) struct Appearance {
    profile: LocalFile,
    saved: Option<Preference>,
    pub(super) warning: Option<String>,
}

impl Appearance {
    pub(super) fn open(dir: Option<&std::path::Path>) -> Self {
        let (profile, result) = LocalFile::open::<Preference>(dir);
        match result {
            Ok(saved) => Self {
                profile,
                saved,
                warning: None,
            },
            Err(message) => Self {
                profile,
                saved: None,
                warning: Some(message),
            },
        }
    }

    pub(super) fn preferred(&self) -> Option<PidTheme> {
        self.saved.map(|v| match v {
            Preference::Gradient => PidTheme::Light,
            Preference::Dark => PidTheme::Dark,
        })
    }

    pub(super) fn remember(&mut self, theme: PidTheme) {
        let preference = match theme {
            PidTheme::Light => Preference::Gradient,
            PidTheme::Dark => Preference::Dark,
        };
        self.warning = self.profile.save(&preference).err();
        if self.warning.is_none() {
            self.saved = Some(preference);
        }
    }
}

pub(super) fn rgb(n: u32) -> Color {
    Color::from_rgb8((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

pub(super) fn pair(theme: PidTheme, gradient: u32, dark: u32) -> Color {
    rgb(match theme {
        PidTheme::Light => gradient,
        PidTheme::Dark => dark,
    })
}

/// Colour of an interface element. Non-interface tokens (e.g. pipe classes) keep their drawing values.
pub(super) trait InterfaceColor {
    fn ui(self, theme: PidTheme) -> Color;
}

impl InterfaceColor for ColorToken {
    fn ui(self, theme: PidTheme) -> Color {
        use ColorToken as C;
        let (day, night) = match self {
            C::BgApp => (0xf3f8fc, 0x0e1824),
            C::BgPanel => (0xffffff, 0x162333),
            C::BgInput => (0xf4f8fc, 0x1a2c3e),
            C::BgRaised => (0xf4f8fb, 0x1b2c3f),
            C::BgHover => (0xedf3f9, 0x1e354c),
            C::Border => (0xd7e1ea, 0x34495e),
            C::BorderStrong => (0x84abd3, 0x5b98d1),
            C::BorderControl => (0x91a6b8, 0x829bb3),
            C::TextPrimary => (0x132d41, 0xe4eef8),
            C::TextSecondary => (0x445e73, 0xb5c8db),
            C::TextMuted => (0x596e80, 0x9cafc3),
            C::Accent => (0x125eab, 0x80c1ff),
            C::AccentSoft => (0xe4ecf5, 0x223e5c),
            C::Amber => (0x8a500d, 0xffcb7b),
            C::AmberSoft => (0xfff1d8, 0x453323),
            C::Danger => (0xa62b43, 0xff93a7),
            C::DangerSoft => (0xfce7eb, 0x4b2635),
            C::Success => (0x056b54, 0x65debc),
            C::SuccessSoft => (0xdcf1e6, 0x153e3d),
            _ => return self.color(theme),
        };
        pair(theme, day, night)
    }
}

pub(super) fn base(theme: PidTheme) -> Background {
    match theme {
        PidTheme::Dark => Background::Color(ColorToken::BgApp.ui(theme)),
        PidTheme::Light => Background::Gradient(
            iced::gradient::Linear::new(Degrees(90.0))
                .add_stop(0.0, rgb(0xe7f0f9))
                .add_stop(0.50, rgb(0xfbfdfe))
                .add_stop(1.0, rgb(0xebf5fc))
                .into(),
        ),
    }
}

pub(super) fn rail(theme: PidTheme) -> container::Style {
    let background = match theme {
        PidTheme::Dark => Background::Color(rgb(0x1c3853)),
        PidTheme::Light => Background::Gradient(
            iced::gradient::Linear::new(Degrees(180.0))
                .add_stop(0.0, rgb(0xb4d5f1))
                .add_stop(0.50, rgb(0xcae5f9))
                .add_stop(1.0, rgb(0xb0d7f2))
                .into(),
        ),
    };
    container::Style {
        background: Some(background),
        border: Border {
            color: pair(theme, 0x9ec5e6, 0x325875),
            width: 1.,
            radius: 22.0.into(),
        },
        ..Default::default()
    }
}

pub(super) fn action(theme: PidTheme) -> Background {
    match theme {
        PidTheme::Dark => Background::Color(rgb(0x196bbe)),
        PidTheme::Light => Background::Gradient(
            iced::gradient::Linear::new(Degrees(120.0))
                .add_stop(0.0, rgb(0x1b73ca))
                .add_stop(1.0, rgb(0x1b5baf))
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_modes_keep_readable_labels_and_distinct_backgrounds() {
        use crate::ui::style::common::wcag_contrast as contrast;
        use ColorToken as C;
        assert!(matches!(base(PidTheme::Light), Background::Gradient(_)));
        assert!(matches!(base(PidTheme::Dark), Background::Color(_)));
        assert!(contrast(Color::WHITE, rgb(0x125eab)) >= 4.5);
        for theme in PidTheme::ALL {
            for (ink, surface) in [
                (C::TextPrimary, C::BgPanel),
                (C::TextMuted, C::BgRaised),
                (C::TextSecondary, C::BgInput),
                (C::Danger, C::DangerSoft),
                (C::Amber, C::AmberSoft),
                (C::Success, C::SuccessSoft),
                (C::Accent, C::AccentSoft),
            ] {
                assert!(
                    contrast(ink.ui(theme), surface.ui(theme)) >= 4.5,
                    "{theme:?} {ink:?} {surface:?}"
                );
            }
        }
    }
}
