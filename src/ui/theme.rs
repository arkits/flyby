//! Colours and metrics after Source's `SourceScheme.res` (the Half-Life 2
//! era VGUI look): translucent grey frames with rounded corners, bevelled
//! controls, off-white Verdana-like text, orange selection, and the HUD's
//! yellow-on-smoked-glass panels.

use super::paint::Rgba;

pub const WHITE: Rgba = Rgba::rgb(255, 255, 255);
pub const OFF_WHITE: Rgba = Rgba::rgb(216, 216, 216);
pub const DULL_WHITE: Rgba = Rgba::rgb(142, 142, 142);
pub const DISABLED: Rgba = Rgba::rgb(110, 110, 110);
pub const DISABLED_SHADOW: Rgba = Rgba::rgb(40, 40, 40);

pub const FRAME_BG: Rgba = Rgba(64, 64, 64, 240);
pub const FRAME_BORDER: Rgba = Rgba(120, 120, 120, 160);
pub const FRAME_SHADOW: Rgba = Rgba(0, 0, 0, 70);
pub const PAGE_BG: Rgba = Rgba(78, 78, 78, 255);
pub const TAB_BG: Rgba = Rgba(56, 56, 56, 255);

pub const BEVEL_LIGHT: Rgba = Rgba(150, 150, 150, 255);
pub const BEVEL_DARK: Rgba = Rgba(28, 28, 28, 255);
pub const CONTROL_BG: Rgba = Rgba(88, 88, 88, 255);
pub const CONTROL_HOVER: Rgba = Rgba(106, 106, 106, 255);
pub const CONTROL_DOWN: Rgba = Rgba(66, 66, 66, 255);
pub const ENTRY_BG: Rgba = Rgba(40, 40, 40, 255);
pub const ENTRY_BG_HOVER: Rgba = Rgba(48, 48, 48, 255);

pub const ORANGE: Rgba = Rgba::rgb(255, 155, 0);
pub const SELECTION: Rgba = Rgba::rgb(184, 108, 0);
pub const SELECTION_DIM: Rgba = Rgba(184, 108, 0, 110);

pub const CONSOLE_TEXT: Rgba = Rgba::rgb(216, 222, 211);
pub const CONSOLE_ECHO: Rgba = Rgba::rgb(255, 255, 255);
pub const CONSOLE_WARN: Rgba = Rgba::rgb(255, 120, 90);
pub const CONSOLE_DIM: Rgba = Rgba::rgb(160, 170, 160);
pub const CONSOLE_CVAR: Rgba = Rgba::rgb(255, 200, 110);

pub const HUD_YELLOW: Rgba = Rgba::rgb(255, 220, 0);
pub const HUD_YELLOW_DIM: Rgba = Rgba(255, 220, 0, 150);
pub const HUD_GLOW: Rgba = Rgba(255, 200, 0, 70);
pub const HUD_BG: Rgba = Rgba(0, 0, 0, 96);
pub const HUD_RED: Rgba = Rgba::rgb(255, 48, 48);

pub const GRAPH_GOOD: Rgba = Rgba::rgb(80, 220, 80);
pub const GRAPH_OK: Rgba = Rgba::rgb(255, 210, 0);
pub const GRAPH_BAD: Rgba = Rgba::rgb(255, 64, 48);

/// Font sizes (logical pixels).
pub const FONT_SMALL: f32 = 11.0;
pub const FONT_NORMAL: f32 = 12.5;
pub const FONT_TITLE: f32 = 13.5;
pub const FONT_MENU: f32 = 21.0;
