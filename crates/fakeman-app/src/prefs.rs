//! Window and appearance preferences, kept in `settings.json` next to the
//! database. A missing or unreadable file gives the defaults, so preferences
//! can never stop the app from starting.

use std::path::{Path, PathBuf};

use gpui_kit::{Bounds, Pixels, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "settings.json";

/// Saved window sizes below this are ignored as broken.
const MIN_WIDTH: f32 = 640.;
const MIN_HEIGHT: f32 = 400.;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
}

impl ThemeChoice {
    pub fn toggled(self) -> Self {
        match self {
            ThemeChoice::Dark => ThemeChoice::Light,
            ThemeChoice::Light => ThemeChoice::Dark,
        }
    }
}

/// The window's restore bounds in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl SavedBounds {
    pub fn from_window(bounds: WindowBounds) -> Self {
        let (restore, maximized) = match bounds {
            WindowBounds::Windowed(b) => (b, false),
            WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
        };
        Self {
            x: f32::from(restore.origin.x),
            y: f32::from(restore.origin.y),
            width: f32::from(restore.size.width),
            height: f32::from(restore.size.height),
            maximized,
        }
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        )
    }

    /// The bounds to reopen with, or `None` when they are too small or lie
    /// on none of `displays` (for example a monitor that was unplugged).
    pub fn to_window_bounds(self, displays: &[Bounds<Pixels>]) -> Option<WindowBounds> {
        let sane = self.width.is_finite()
            && self.height.is_finite()
            && self.width >= MIN_WIDTH
            && self.height >= MIN_HEIGHT;
        let bounds = self.bounds();
        if !sane || !displays.iter().any(|display| display.intersects(&bounds)) {
            return None;
        }
        Some(if self.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeChoice,
    pub window: Option<SavedBounds>,
    pub sidebar_width: Option<f32>,
    pub response_height: Option<f32>,
}

impl Prefs {
    /// `settings.json` in the same folder as the database.
    pub fn default_path() -> Option<PathBuf> {
        let db = fakeman_store::default_db_path().ok()?;
        Some(db.with_file_name(FILE_NAME))
    }

    /// Reads the preferences, falling back to the defaults on any problem.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }

    /// A saved panel size, if it is a usable number.
    pub fn panel_size(saved: Option<f32>, default: Pixels) -> Pixels {
        saved
            .filter(|size| size.is_finite() && *size > 0.)
            .map(px)
            .unwrap_or(default)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, WindowBounds, point, px, size};

    use super::{Prefs, SavedBounds, ThemeChoice};

    fn display() -> Bounds<gpui_kit::Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(1920.), px(1080.)))
    }

    #[test]
    fn preferences_round_trip_through_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let prefs = Prefs {
            theme: ThemeChoice::Light,
            window: Some(SavedBounds {
                x: 10.,
                y: 20.,
                width: 1200.,
                height: 700.,
                maximized: true,
            }),
            sidebar_width: Some(300.),
            response_height: None,
        };
        prefs.save(&path).unwrap();
        assert_eq!(Prefs::load(&path), prefs);
    }

    #[test]
    fn a_missing_or_broken_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Prefs::load(&path), Prefs::default());
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        std::fs::write(&path, r#"{"theme":"light"}"#).unwrap();
        assert_eq!(Prefs::load(&path).theme, ThemeChoice::Light);
    }

    #[test]
    fn window_bounds_are_restored_only_when_usable() {
        let saved = SavedBounds {
            x: 100.,
            y: 100.,
            width: 1000.,
            height: 700.,
            maximized: false,
        };
        assert_eq!(
            saved.to_window_bounds(&[display()]),
            Some(WindowBounds::Windowed(saved.bounds()))
        );
        let off_screen = SavedBounds { x: 5000., ..saved };
        assert_eq!(off_screen.to_window_bounds(&[display()]), None);
        let tiny = SavedBounds {
            width: 50.,
            ..saved
        };
        assert_eq!(tiny.to_window_bounds(&[display()]), None);
        let round_trip = SavedBounds::from_window(WindowBounds::Maximized(saved.bounds()));
        assert!(round_trip.maximized);
        assert_eq!(round_trip.bounds(), saved.bounds());
    }
}
