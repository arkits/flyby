//! Flight deck palette and logical type sizes.
use super::paint::Rgba;

pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);
pub const OFF_WHITE: Rgba = Rgba::rgb(218, 236, 241);
pub const DULL_WHITE: Rgba = Rgba::rgb(146, 176, 189);
pub const DISABLED: Rgba = Rgba::rgb(110, 110, 110);
pub const DISABLED_SHADOW: Rgba = Rgba::rgb(8, 22, 32);

pub const FRAME_BG: Rgba = Rgba(9, 21, 32, 240);
pub const FRAME_BORDER: Rgba = Rgba(91, 158, 178, 160);
pub const FRAME_SHADOW: Rgba = Rgba(0, 0, 0, 70);
pub const PAGE_BG: Rgba = Rgba(18, 35, 48, 255);
pub const TAB_BG: Rgba = Rgba(11, 25, 38, 255);

pub const BEVEL_LIGHT: Rgba = Rgba(78, 119, 137, 255);
pub const BEVEL_DARK: Rgba = Rgba(6, 17, 26, 255);
pub const CONTROL_BG: Rgba = Rgba(34, 60, 76, 255);
pub const CONTROL_HOVER: Rgba = Rgba(42, 84, 98, 255);
pub const CONTROL_DOWN: Rgba = Rgba(23, 48, 60, 255);
pub const ENTRY_BG: Rgba = Rgba(8, 22, 32, 255);
pub const ENTRY_BG_HOVER: Rgba = Rgba(14, 33, 48, 255);

pub const ORANGE: Rgba = Rgba::rgb(255, 178, 77);
pub const SELECTION: Rgba = Rgba::rgb(184, 108, 0);
pub const SELECTION_DIM: Rgba = Rgba(184, 108, 0, 110);

pub const CONSOLE_TEXT: Rgba = Rgba::rgb(216, 222, 211);
pub const CONSOLE_ECHO: Rgba = Rgba::rgb(255, 255, 255);
pub const CONSOLE_WARN: Rgba = Rgba::rgb(255, 120, 90);
pub const CONSOLE_DIM: Rgba = Rgba::rgb(160, 170, 160);
pub const CONSOLE_CVAR: Rgba = Rgba::rgb(255, 200, 110);

pub const HUD_YELLOW: Rgba = Rgba::rgb(126, 255, 201);
pub const HUD_YELLOW_DIM: Rgba = Rgba(126, 255, 201, 150);
pub const HUD_GLOW: Rgba = Rgba(37, 255, 179, 70);
pub const HUD_BG: Rgba = Rgba(0, 0, 0, 96);
pub const HUD_RED: Rgba = Rgba::rgb(255, 48, 48);

pub const GRAPH_GOOD: Rgba = Rgba::rgb(80, 220, 80);
pub const GRAPH_OK: Rgba = Rgba::rgb(255, 210, 0);
pub const GRAPH_BAD: Rgba = Rgba::rgb(255, 64, 48);

/// Font sizes (logical pixels).
pub const FONT_SMALL: f32 = 12.0;
pub const FONT_NORMAL: f32 = 14.0;
pub const FONT_TITLE: f32 = 15.0;
pub const FONT_MENU: f32 = 21.0;
