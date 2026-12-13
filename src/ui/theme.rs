//! Flight deck palette and logical type sizes.
use super::paint::Rgba;

pub const INK: Rgba = Rgba::rgb(6, 4, 5);
pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);
pub const OFF_WHITE: Rgba = Rgba::rgb(244, 232, 220);
pub const DULL_WHITE: Rgba = Rgba::rgb(182, 163, 151);
pub const DISABLED: Rgba = Rgba::rgb(132, 110, 96);
pub const DISABLED_SHADOW: Rgba = Rgba::rgb(6, 4, 5);

pub const FRAME_BG: Rgba = Rgba::rgb(11, 6, 7);
pub const FRAME_BORDER: Rgba = Rgba::rgb(240, 135, 36);
pub const FRAME_SHADOW: Rgba = Rgba(0, 0, 0, 70);
pub const PAGE_BG: Rgba = Rgba::rgb(11, 6, 7);
pub const TAB_BG: Rgba = Rgba::rgb(18, 9, 10);

pub const BEVEL_LIGHT: Rgba = Rgba::rgb(158, 85, 28);
pub const BEVEL_DARK: Rgba = Rgba::rgb(96, 51, 18);
pub const CONTROL_BG: Rgba = Rgba::rgb(22, 12, 9);
pub const CONTROL_HOVER: Rgba = Rgba::rgb(72, 32, 9);
pub const CONTROL_DOWN: Rgba = Rgba::rgb(103, 48, 6);
pub const ENTRY_BG: Rgba = Rgba::rgb(6, 4, 5);
pub const ENTRY_BG_HOVER: Rgba = Rgba::rgb(36, 19, 9);

pub const ORANGE: Rgba = Rgba::rgb(240, 135, 36);
pub const SELECTION: Rgba = Rgba::rgb(240, 135, 36);
pub const SELECTION_DIM: Rgba = Rgba(184, 108, 0, 110);

pub const CONSOLE_TEXT: Rgba = Rgba::rgb(244, 232, 220);
pub const CONSOLE_ECHO: Rgba = Rgba::rgb(255, 255, 255);
pub const CONSOLE_WARN: Rgba = Rgba::rgb(255, 120, 90);
pub const CONSOLE_DIM: Rgba = Rgba::rgb(198, 164, 139);
pub const CONSOLE_CVAR: Rgba = Rgba::rgb(240, 135, 36);

pub const MINT: Rgba = Rgba::rgb(94, 227, 155);
pub const MINT_DIM: Rgba = Rgba(94, 227, 155, 210);
pub const HUD_GLOW: Rgba = Rgba(94, 227, 155, 70);
pub const HUD_BG: Rgba = Rgba(6, 4, 5, 211);
pub const HUD_RED: Rgba = Rgba::rgb(227, 28, 24);

pub const GRAPH_GOOD: Rgba = Rgba::rgb(94, 227, 155);
pub const GRAPH_OK: Rgba = Rgba::rgb(255, 210, 0);
pub const GRAPH_BAD: Rgba = Rgba::rgb(227, 28, 24);

/// Font sizes (logical pixels).
pub const FONT_SMALL: f32 = 12.0;
pub const FONT_NORMAL: f32 = 14.0;
pub const FONT_TITLE: f32 = 15.0;
pub const FONT_MENU: f32 = 21.0;
