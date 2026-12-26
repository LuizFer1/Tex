use serde::{Deserialize, Serialize};

use crate::settings::Animations;

/// A visual design: colors for both themes, shapes, type and artwork. The `.slint` files
/// only read the `Tokens` global, so adding a design never touches them.
#[derive(Debug)]
pub struct Design {
    pub id: &'static str,
    pub glass: bool,
    pub light: Colors,
    pub dark: Colors,
    pub shape: Shape,
    pub typography: Typography,
    pub art: Art,
    pub motion: Motion,
}

/// A color with alpha written as `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub action: u32,
    pub action_strong: u32,
    pub highlight: u32,
    pub paper: u32,
    pub paper_2: u32,
    pub field: u32,
    pub row_hover: u32,
    pub ink: u32,
    pub ink_2: u32,
    pub ink_3: u32,
    pub muted: u32,
    pub muted_2: u32,
    pub border: u32,
    pub border_2: u32,
    pub control_off: u32,
    pub control_off_2: u32,
    pub warn: u32,
    pub warn_text: u32,
    /// The warning icon of the copy notice, whose background is `ink`.
    pub warn_on_ink: u32,
    pub danger: u32,
    pub danger_hover: u32,
    pub danger_bg: u32,
    pub on_action: u32,
    pub on_action_muted: u32,
    pub highlight_row: u32,
    pub type_file: u32,
    pub type_folder: u32,
    pub type_image: u32,
    pub type_app: u32,
    pub scrollbar: u32,
    pub banner: u32,
    pub banner_ink: u32,
    pub banner_ink_2: u32,
    pub banner_kicker: u32,
    pub banner_hover: u32,
    pub close_hover: u32,
    pub close_hover_ink: u32,
    pub action_tint: u32,
    pub shadow: u32,
    pub window_ring: u32,
    pub paper_top: u32,
    pub paper_bottom: u32,
    pub window_border: u32,
    pub gloss: Rgba,
    pub shine: Rgba,
    pub selection: Rgba,
    pub selection_ring: Rgba,
    pub selection_shine: Rgba,
    pub selected_ink: u32,
    pub selected_muted: u32,
    pub segment_bg: u32,
    pub segment_on: u32,
    pub keycap: u32,
    pub keycap_ring: u32,
    pub tag: u32,
    pub tag_ink: u32,
    pub tag_ring: u32,
    pub footer_top: u32,
    pub footer_bottom: u32,
    pub tab_top: u32,
    pub tab_bottom: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub radius_control: f32,
    pub radius_card: f32,
    pub radius_tab: f32,
    pub radius_window: f32,
    pub radius_art: f32,
    pub border_control: f32,
    pub border_strong: f32,
    pub focus_width: f32,
    pub scrollbar_width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Typography {
    pub ui_font: &'static str,
    pub mono_font: &'static str,
    pub size_search: f32,
    pub size_history_input: f32,
    pub size_title: f32,
    pub size_banner: f32,
    pub size_result: f32,
    pub size_tab: f32,
    pub size_label: f32,
    pub size_check: f32,
    pub size_body: f32,
    pub size_button: f32,
    pub size_desc: f32,
    pub size_path: f32,
    pub size_meta: f32,
    pub size_kicker: f32,
    pub size_key: f32,
    pub size_hero: f32,
    pub size_question: f32,
    pub size_badge: f32,
    pub weight_search: i32,
    pub weight_result: i32,
}

/// The two animation durations in milliseconds: `fast_ms` for the popup's entrance, the
/// selection and colors, `base_ms` for panels, tabs and toasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    pub fast_ms: u32,
    pub base_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art {
    Mascot,
}

pub const MASCOT: Design = Design {
    id: "mascot",
    glass: false,
    light: Colors {
        action: 0x2E9E3F,
        action_strong: 0x1F7D30,
        highlight: 0xF9C623,
        paper: 0xFFFAEC,
        paper_2: 0xFBF1CF,
        field: 0xFFFDF5,
        row_hover: 0xFDF4D6,
        ink: 0x2A2117,
        ink_2: 0x5A4A2E,
        ink_3: 0x3F3220,
        muted: 0x7A6A48,
        muted_2: 0xA89670,
        border: 0xEAD9A8,
        border_2: 0xF0E4BD,
        control_off: 0xA08C5C,
        control_off_2: 0xD9C58D,
        warn: 0xF5A623,
        warn_text: 0x9C6400,
        warn_on_ink: 0xF5A623,
        danger: 0xD6452B,
        danger_hover: 0xB3321B,
        danger_bg: 0xFBE3DC,
        on_action: 0xFFFAEC,
        on_action_muted: 0xD3ECC9,
        highlight_row: 0xFBE79A,
        type_file: 0x4A7BF7,
        type_folder: 0xF5A623,
        type_image: 0x8B45C9,
        type_app: 0x2E9E3F,
        scrollbar: 0xD9C58D,
        banner: 0xF9C623,
        banner_ink: 0x2A2117,
        banner_ink_2: 0x5A4A2E,
        banner_kicker: 0x6A5410,
        banner_hover: 0xE3B012,
        close_hover: 0xC42B1C,
        close_hover_ink: 0xFFFFFF,
        action_tint: 0xE6F2DC,
        shadow: 0x000000,
        window_ring: 0x2E9E3F,
        paper_top: 0xFFFAEC,
        paper_bottom: 0xFFFAEC,
        window_border: 0x2E9E3F,
        gloss: Rgba(0),
        shine: Rgba(0),
        selection: Rgba(0x2E9E3FFF),
        selection_ring: Rgba(0),
        selection_shine: Rgba(0),
        selected_ink: 0xFFFAEC,
        selected_muted: 0xD3ECC9,
        segment_bg: 0xFBF1CF,
        segment_on: 0xFFFDF5,
        keycap: 0xFFFDF5,
        keycap_ring: 0xEAD9A8,
        tag: 0xE6F2DC,
        tag_ink: 0x1F7D30,
        tag_ring: 0xEAD9A8,
        footer_top: 0xFBF1CF,
        footer_bottom: 0xFBF1CF,
        tab_top: 0x2E9E3F,
        tab_bottom: 0x2E9E3F,
    },
    dark: Colors {
        action: 0x2E9E3F,
        action_strong: 0x5FCF6E,
        highlight: 0xF9C623,
        paper: 0x1F1A14,
        paper_2: 0x2A241A,
        field: 0x17130E,
        row_hover: 0x2A241A,
        ink: 0xF3EAD3,
        ink_2: 0xD0C3A0,
        ink_3: 0xE2D7B8,
        muted: 0xB3A37C,
        muted_2: 0x8A7A55,
        border: 0x4A3F2A,
        border_2: 0x352D1F,
        control_off: 0x8A7A55,
        control_off_2: 0x5A4C30,
        warn: 0xF5A623,
        warn_text: 0xF5A623,
        warn_on_ink: 0x9C6400,
        danger: 0xF26A4E,
        danger_hover: 0xD6452B,
        danger_bg: 0x4A211A,
        on_action: 0xF7FBEF,
        on_action_muted: 0xD3ECC9,
        highlight_row: 0x6A5410,
        type_file: 0x4A7BF7,
        type_folder: 0xF5A623,
        type_image: 0x8B45C9,
        type_app: 0x2E9E3F,
        scrollbar: 0x5A4C30,
        banner: 0xF9C623,
        banner_ink: 0x2A2117,
        banner_ink_2: 0x5A4A2E,
        banner_kicker: 0x3A2E08,
        banner_hover: 0xE3B012,
        close_hover: 0xC42B1C,
        close_hover_ink: 0xFFFFFF,
        action_tint: 0x243A22,
        shadow: 0x000000,
        window_ring: 0x4A3F2A,
        paper_top: 0x1F1A14,
        paper_bottom: 0x1F1A14,
        window_border: 0x4A3F2A,
        gloss: Rgba(0),
        shine: Rgba(0),
        selection: Rgba(0x2E9E3FFF),
        selection_ring: Rgba(0),
        selection_shine: Rgba(0),
        selected_ink: 0xF7FBEF,
        selected_muted: 0xD3ECC9,
        segment_bg: 0x2A241A,
        segment_on: 0x17130E,
        keycap: 0x17130E,
        keycap_ring: 0x4A3F2A,
        tag: 0x243A22,
        tag_ink: 0x5FCF6E,
        tag_ring: 0x4A3F2A,
        footer_top: 0x2A241A,
        footer_bottom: 0x2A241A,
        tab_top: 0x2E9E3F,
        tab_bottom: 0x2E9E3F,
    },
    shape: Shape {
        radius_control: 3.0,
        radius_card: 5.0,
        radius_tab: 6.0,
        radius_window: 8.0,
        radius_art: 16.0,
        border_control: 1.0,
        border_strong: 1.5,
        focus_width: 2.0,
        scrollbar_width: 10.0,
    },
    typography: Typography {
        ui_font: "Nunito",
        mono_font: "IBM Plex Mono",
        size_search: 24.0,
        size_history_input: 18.0,
        size_title: 20.0,
        size_banner: 16.0,
        size_result: 15.0,
        size_tab: 15.0,
        size_label: 14.0,
        size_check: 14.0,
        size_body: 13.0,
        size_button: 12.0,
        size_desc: 12.0,
        size_path: 12.0,
        size_meta: 12.0,
        size_kicker: 11.0,
        size_key: 11.0,
        size_hero: 24.0,
        size_question: 22.0,
        size_badge: 11.0,
        weight_search: 400,
        weight_result: 400,
    },
    art: Art::Mascot,
    motion: Motion {
        fast_ms: 80,
        base_ms: 120,
    },
};

pub const GLASS: Design = Design {
    id: "glass",
    glass: true,
    light: Colors {
        muted: 0x73633F,
        selected_ink: 0x2A2117,
        selected_muted: 0x73633F,
        paper_top: 0xFFFDF6,
        paper_bottom: 0xF8EFD6,
        window_border: 0xE3CF98,
        window_ring: 0xE3CF98,
        gloss: Rgba(0xFFFFFFB3),
        shine: Rgba(0xFFFFFFFF),
        selection: Rgba(0xFDEBA0FF),
        selection_ring: Rgba(0xEFC640FF),
        selection_shine: Rgba(0xFFFFFFCC),
        segment_bg: 0xEFE3BF,
        segment_on: 0xFFFDF8,
        keycap: 0xFFFDF5,
        keycap_ring: 0xE0CC94,
        tag: 0xE6F2DC,
        tag_ink: 0x1F7D30,
        tag_ring: 0xBFE0B0,
        footer_top: 0xF8EED2,
        footer_bottom: 0xF3E6C2,
        tab_top: 0x43B955,
        tab_bottom: 0x2E9E3F,
        ..MASCOT.light
    },
    dark: Colors {
        selected_ink: 0xF3EAD3,
        selected_muted: 0xB3A37C,
        paper_top: 0x2A241A,
        paper_bottom: 0x1A1610,
        window_border: 0x4A3F2A,
        window_ring: 0x4A3F2A,
        gloss: Rgba(0xFFF0C80F),
        shine: Rgba(0xFFF0C824),
        selection: Rgba(0xF9C62333),
        selection_ring: Rgba(0xF9C6238C),
        selection_shine: Rgba(0xFFF0C81A),
        segment_bg: 0x14110C,
        segment_on: 0x3A3124,
        keycap: 0x2F281D,
        keycap_ring: 0x54482F,
        tag: 0x243A22,
        tag_ink: 0x8FDC9B,
        tag_ring: 0x35552F,
        footer_top: 0x1F1A13,
        footer_bottom: 0x18140E,
        tab_top: 0x43B955,
        tab_bottom: 0x2E9E3F,
        ..MASCOT.dark
    },
    shape: Shape {
        radius_control: 6.0,
        radius_card: 10.0,
        radius_tab: 9.0,
        radius_window: 14.0,
        radius_art: 16.0,
        ..MASCOT.shape
    },
    typography: Typography {
        weight_search: 600,
        weight_result: 700,
        ..MASCOT.typography
    },
    art: Art::Mascot,
    motion: Motion {
        fast_ms: 80,
        base_ms: 120,
    },
};

pub const DESIGNS: &[&Design] = &[&MASCOT, &GLASS];

/// The visual the user picks in Settings; `id` is the matching entry of `DESIGNS`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesignChoice {
    #[default]
    Classic,
    Glass,
}

impl DesignChoice {
    pub fn id(self) -> &'static str {
        match self {
            DesignChoice::Classic => MASCOT.id,
            DesignChoice::Glass => GLASS.id,
        }
    }
}

pub fn design(id: &str) -> &'static Design {
    DESIGNS
        .iter()
        .copied()
        .find(|design| design.id == id)
        .unwrap_or(&MASCOT)
}

impl Design {
    /// The corner radii a popup window is cut with: the tab's and the body's. The classic uses
    /// the tab's for both.
    pub fn cut_radii(&self) -> (f32, f32) {
        let body = if self.glass {
            self.shape.radius_window
        } else {
            self.shape.radius_tab
        };
        (self.shape.radius_tab, body)
    }
}

pub fn colors(design: &Design, dark: bool) -> &Colors {
    if dark { &design.dark } else { &design.light }
}

/// The `[fast, base]` durations in milliseconds a window gets: zero when the user turned the
/// animations off, or left them on automatic while Windows has them off (`system_on`).
pub fn motion_ms(design: &Design, animations: Animations, system_on: bool) -> [u32; 2] {
    let on = match animations {
        Animations::Auto => system_on,
        Animations::On => true,
        Animations::Off => false,
    };
    if on {
        [design.motion.fast_ms, design.motion.base_ms]
    } else {
        [0, 0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_colors_and_sizes_exist() {
        assert_eq!(MASCOT.light.action_tint, 0xE6F2DC);
        assert_ne!(MASCOT.dark.action_tint, MASCOT.light.action_tint);
        assert_eq!(MASCOT.light.shadow, 0x000000);
        assert_eq!(MASCOT.typography.size_hero, 24.0);
        assert_eq!(MASCOT.typography.size_question, 22.0);
        assert_eq!(MASCOT.typography.size_badge, 11.0);
    }

    #[test]
    fn text_sizes_are_whole_pixels() {
        for design in DESIGNS {
            let t = &design.typography;
            let sizes = [
                t.size_search,
                t.size_history_input,
                t.size_title,
                t.size_banner,
                t.size_result,
                t.size_tab,
                t.size_label,
                t.size_check,
                t.size_body,
                t.size_button,
                t.size_desc,
                t.size_path,
                t.size_meta,
                t.size_kicker,
                t.size_key,
                t.size_hero,
                t.size_question,
                t.size_badge,
            ];
            assert!(
                sizes.iter().all(|size| size.fract() == 0.0),
                "{}: {sizes:?}",
                design.id
            );
        }
    }

    #[test]
    fn the_window_ring_is_green_only_in_light() {
        assert_eq!(MASCOT.light.window_ring, MASCOT.light.action);
        assert_eq!(MASCOT.dark.window_ring, MASCOT.dark.border);
    }

    #[test]
    fn unknown_id_falls_back_to_the_mascot() {
        assert_eq!(design("nope").id, MASCOT.id);
        assert_eq!(design("mascot").id, "mascot");
    }

    #[test]
    fn ids_are_unique() {
        for (index, design) in DESIGNS.iter().enumerate() {
            assert!(
                DESIGNS[index + 1..]
                    .iter()
                    .all(|other| other.id != design.id)
            );
        }
    }

    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((color >> shift) as u8) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn the_classic_keeps_the_flat_look() {
        for colors in [&MASCOT.light, &MASCOT.dark] {
            assert_eq!(colors.paper_top, colors.paper);
            assert_eq!(colors.paper_bottom, colors.paper);
            assert_eq!(colors.selection, Rgba(colors.action << 8 | 0xFF));
            assert_eq!(colors.selected_ink, colors.on_action);
            assert_eq!(colors.selected_muted, colors.on_action_muted);
            assert_eq!(colors.gloss, Rgba(0));
            assert_eq!(colors.shine, Rgba(0));
            assert_eq!(colors.selection_ring, Rgba(0));
            assert_eq!(colors.selection_shine, Rgba(0));
            assert_eq!(colors.tab_top, colors.action);
            assert_eq!(colors.tab_bottom, colors.action);
            assert_eq!(colors.footer_top, colors.paper_2);
            assert_eq!(colors.footer_bottom, colors.paper_2);
        }
        assert_eq!(MASCOT.typography.weight_search, 400);
        assert_eq!(MASCOT.typography.weight_result, 400);
    }

    #[test]
    fn the_cut_radii_are_the_tab_radius_twice_only_in_the_classic() {
        assert_eq!(MASCOT.cut_radii(), (6.0, 6.0));
        assert_eq!(GLASS.cut_radii(), (9.0, 14.0));
    }

    #[test]
    fn the_glass_design_is_registered_and_rounder() {
        assert_eq!(design("glass").id, "glass");
        assert_eq!(DesignChoice::Classic.id(), "mascot");
        assert_eq!(DesignChoice::Glass.id(), "glass");
        assert_eq!(GLASS.shape.radius_tab, 9.0);
        assert_eq!(GLASS.shape.radius_window, 14.0);
        assert_eq!(GLASS.typography.weight_search, 600);
        assert_eq!(GLASS.typography.weight_result, 700);
        assert_eq!(GLASS.light.muted, 0x73633F);
        assert_eq!(GLASS.dark.muted, MASCOT.dark.muted);
    }

    #[test]
    fn the_glass_muted_text_is_readable() {
        assert!(contrast(GLASS.light.muted, GLASS.light.paper_bottom) >= 4.5);
        assert!(contrast(GLASS.dark.muted, GLASS.dark.paper_bottom) >= 4.5);
        for design in DESIGNS {
            for colors in [&design.light, &design.dark] {
                assert!(contrast(colors.warn_on_ink, colors.ink) >= 3.0);
            }
        }
    }

    #[test]
    fn dark_changes_the_paper_but_not_the_action_color() {
        let light = colors(&MASCOT, false);
        let dark = colors(&MASCOT, true);
        assert_eq!(light.paper, 0xFFFAEC);
        assert_eq!(dark.paper, 0x1F1A14);
        assert_eq!(light.action, dark.action);
    }

    #[test]
    fn both_designs_share_the_motion_durations() {
        for design in DESIGNS {
            assert_eq!(
                design.motion,
                Motion {
                    fast_ms: 80,
                    base_ms: 120
                }
            );
        }
    }

    #[test]
    fn motion_follows_the_choice_and_the_system() {
        for design in DESIGNS {
            assert_eq!(motion_ms(design, Animations::Auto, true), [80, 120]);
            assert_eq!(motion_ms(design, Animations::Auto, false), [0, 0]);
            assert_eq!(motion_ms(design, Animations::On, false), [80, 120]);
            assert_eq!(motion_ms(design, Animations::On, true), [80, 120]);
            assert_eq!(motion_ms(design, Animations::Off, true), [0, 0]);
            assert_eq!(motion_ms(design, Animations::Off, false), [0, 0]);
        }
    }
}
