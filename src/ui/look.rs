//! What the look settings make of the box. examples/demo.rs uses this too.

use kitesurf::ink;
use kitesurf::settings::Settings;
use slint::{Color, ComponentHandle};

use super::{KitesurfBox, Theme};

/// Everything that follows from the colors the user picked.
struct Look {
    back: Color,
    text: Color,
    accent: Color,
    amber: Color,
    red: Color,
}

impl Look {
    fn new(back: ink::Color, text: Option<ink::Color>) -> Self {
        let color = |[r, g, b, _]: ink::Color| Color::from_rgb_f32(r, g, b);
        // As bright as the eye sees it, from 0 to 1. Black and white stand out from this one equally well.
        let bright = |[r, g, b, _]: ink::Color| r.powf(2.2) * 0.2126 + g.powf(2.2) * 0.7152 + b.powf(2.2) * 0.0722;
        let is_light = bright(back) > 0.18;
        let rgb = Color::from_rgb_u8;
        let (words, accent) = if is_light { (rgb(10, 10, 10), rgb(0, 0, 0)) } else { (rgb(245, 245, 245), rgb(255, 255, 255)) };
        let (amber, red) = if is_light { (rgb(138, 75, 0), rgb(176, 0, 16)) } else { (rgb(255, 179, 64), rgb(255, 69, 58)) };
        Self { back: color(back), text: text.map_or(words, color), accent: text.map_or(accent, color), amber, red }
    }

    /// Between the background and the text.
    fn between(&self, part: f32) -> Color {
        self.text.mix(&self.back, part)
    }
}

/// Everything about the look that doesn't depend on the screen.
pub fn dress(view: &KitesurfBox, settings: &Settings) {
    let larger = settings.box_size as f32 / 100.0;
    let look = Look::new(ink::color(&settings.box_color).unwrap_or([0.0, 0.0, 0.0, 1.0]), ink::color(&settings.box_text));
    let theme = view.global::<Theme>();
    theme.set_unit(larger);
    theme.set_larger_text(settings.text_size as f32 / 100.0);
    theme.set_back(look.back);
    theme.set_text(look.text);
    theme.set_accent(look.accent);
    theme.set_accent_hover(look.accent.mix(&look.back, 0.84));
    theme.set_on_accent(look.back);
    theme.set_raised(look.between(0.06));
    theme.set_raised_hover(look.between(0.12));
    theme.set_line(look.between(0.17));
    theme.set_dim(look.between(0.65));
    theme.set_amber(look.amber);
    theme.set_red(look.red);
    view.set_card(look.back.with_alpha(settings.box_opacity as f32 / 100.0));
    view.set_corners(settings.box_corners as f32 * larger);
    view.set_border(settings.box_border as f32);
    let border = ink::color(&settings.box_border_color).map(|[r, g, b, _]| Color::from_rgb_f32(r, g, b));
    view.set_border_shade(border.unwrap_or_else(|| look.between(0.21)));
    view.set_least_height(settings.box_height as f32 * larger);
    view.set_has_icon(settings.box_icon);
    view.set_moves(settings.box_motion);
    view.set_can_drag(settings.box_drag);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_can_always_be_read() {
        for name in ["black", "white", "red", "yellow", "blue", "#808080", "#0a2a6a", "pink"] {
            let look = Look::new(ink::color(name).unwrap(), None);
            let bright = |color: Color| {
                let part = |part: u8| (f32::from(part) / 255.0).powf(2.2);
                part(color.red()) * 0.2126 + part(color.green()) * 0.7152 + part(color.blue()) * 0.0722 + 0.05
            };
            let (a, b) = (bright(look.back), bright(look.text));
            assert!(a.max(b) / a.min(b) >= 4.5, "{name}: {}", a.max(b) / a.min(b));
        }
    }
}
