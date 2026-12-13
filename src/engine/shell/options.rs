//! The options dialog's pages and their row widgets.

use super::*;

pub(super) fn row_label(ui: &mut Ui, x: f32, y: f32, t: &str) {
    let lh = ui.c.line_height(Face::Regular, FONT_NORMAL);
    ui.text(x, y + (24.0 - lh) / 2.0, t, FONT_NORMAL, OFF_WHITE);
}

pub(super) fn combo_row(
    ui: &mut Ui,
    o: &mut OptionsDialog,
    r: Rect,
    y: f32,
    label: &str,
    name: &'static str,
    items: &[&str],
) {
    row_label(ui, r.x, y, label);
    let mut sel = o.get(name) as usize;
    if ui.combo(
        id(name),
        Rect::new(r.x + 190.0, y, (r.w - 190.0).min(280.0), 24.0),
        items,
        &mut sel,
    ) {
        o.set(name, sel as f64);
    }
}

pub(super) fn mapped_combo_row(
    ui: &mut Ui,
    o: &mut OptionsDialog,
    r: Rect,
    y: f32,
    label: &str,
    name: &'static str,
    items: &[&str],
    values: &[f64],
) {
    row_label(ui, r.x, y, label);
    let v = o.get(name);
    let mut sel = values
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - v).abs().partial_cmp(&(b.1 - v).abs()).unwrap())
        .map(|(i, _)| i)
        .unwrap_or(0);
    if ui.combo(
        id(name),
        Rect::new(r.x + 190.0, y, (r.w - 190.0).min(280.0), 24.0),
        items,
        &mut sel,
    ) {
        o.set(name, values[sel]);
    }
}

pub(super) fn slider_row(
    ui: &mut Ui,
    o: &mut OptionsDialog,
    r: Rect,
    y: f32,
    label: &str,
    name: &'static str,
    lo: f64,
    hi: f64,
    step: f64,
    fmt: &dyn Fn(f64) -> String,
) {
    row_label(ui, r.x, y, label);
    let mut v = o.get(name);
    let sw = (r.w - 190.0 - 64.0).min(240.0);
    if ui.slider(
        id(name),
        Rect::new(r.x + 190.0, y + 2.0, sw, 22.0),
        lo,
        hi,
        step,
        &mut v,
    ) {
        o.set(name, v);
    }
    ui.text(r.x + 190.0 + sw + 12.0, y + 4.0, &fmt(v), FONT_NORMAL, WHITE);
}

pub(super) fn check_row(ui: &mut Ui, o: &mut OptionsDialog, x: f32, y: f32, label: &str, name: &'static str) {
    let mut b = o.get(name) != 0.0;
    if ui.checkbox(id(name), x, y, label, &mut b) {
        o.set(name, if b { 1.0 } else { 0.0 });
    }
}

/// An etched group box with a title.
pub(super) fn group(ui: &mut Ui, r: Rect, title: &str) {
    let tw = ui.c.measure(title, Face::Regular, FONT_NORMAL);
    let light = BEVEL_LIGHT.with_alpha(90);
    let dark = BEVEL_DARK.with_alpha(200);
    let ty = r.y + 7.0;
    for (c, d) in [(dark, 0.0), (light, 1.0)] {
        ui.c.hline(r.x + d, ty + d, 8.0, c);
        ui.c.hline(r.x + 14.0 + tw + d, ty + d, r.w - 14.0 - tw, c);
        ui.c.vline(r.x + d, ty + d, r.h - 7.0, c);
        ui.c.vline(r.right() - 1.0 + d, ty + d, r.h - 7.0, c);
        ui.c.hline(r.x + d, r.bottom() - 1.0 + d, r.w, c);
    }
    ui.text(r.x + 11.0, r.y, title, FONT_NORMAL, WHITE);
}

pub(super) fn hint(ui: &mut Ui, r: Rect, text: &str) {
    ui.text(r.x, r.bottom() - 14.0, text, FONT_SMALL, DULL_WHITE);
}

pub(super) fn page_video(ui: &mut Ui, o: &mut OptionsDialog, e: &Engine, r: Rect, cmds: &mut Vec<String>) {
    let mut y = r.y;
    let sp = 34.0;
    // One-click presets; the dialog reopens on the values they set.
    ui.text_in(
        Rect::new(r.x, y, 180.0, 24.0),
        0.0,
        "Graphics preset",
        Face::Regular,
        FONT_NORMAL,
        OFF_WHITE,
    );
    let preset = e.gfx_preset();
    if let Some(i) = ui.segmented(
        id("opt-gfx"),
        Rect::new(r.x + 190.0, y, (r.w - 190.0).min(280.0), 24.0),
        &["Original", "Improved"],
        preset,
        true,
    ) {
        if Some(i) != preset {
            cmds.push(format!("gfx_preset {}; options 0", crate::engine::GFX_PRESETS[i].0));
        }
    }
    y += sp;
    if e.gpu_available {
        combo_row(ui, o, r, y, "Renderer", "r_renderer", RENDERER_NAMES);
        y += sp;
    }
    combo_row(ui, o, r, y, "Render resolution", "mat_resolution_scale", RES_NAMES);
    let (rw, rh) = e.render_size_for(o.get("mat_resolution_scale") as usize);
    let cx = r.x + 190.0 + (r.w - 190.0).min(280.0) + 10.0;
    let readout = cx + 60.0 < r.right();
    if readout {
        ui.text(cx, y + 5.0, &format!("{rw}×{rh}"), FONT_SMALL, DULL_WHITE);
    }
    y += sp;
    combo_row(ui, o, r, y, "Anti-aliasing", "mat_supersample", SS_NAMES);
    let k = o.get("mat_supersample") as usize + 1;
    if readout && k > 1 {
        ui.text(cx, y + 5.0, &format!("{}×{}", rw * k, rh * k), FONT_SMALL, DULL_WHITE);
    }
    y += sp;
    combo_row(ui, o, r, y, "Upscale filter", "mat_filter", FILTER_NAMES);
    y += sp;
    mapped_combo_row(ui, o, r, y, "Frame rate limit", "fps_max", FPSMAX_NAMES, FPSMAX_VALUES);
    y += sp + 2.0;
    check_row(
        ui,
        o,
        r.x,
        y,
        "32-bit colour (the original uses 16-bit)",
        "mat_truecolor",
    );
    y += 32.0;
    slider_row(ui, o, r, y, "Brightness", "mat_brightness", 0.5, 2.0, 0.05, &|v| {
        format!("{v:.2}")
    });
    y += sp;
    slider_row(ui, o, r, y, "Contrast", "mat_contrast", 0.5, 1.5, 0.05, &|v| {
        format!("{v:.2}")
    });
    let gpu = e.gpu_available && o.get("r_renderer") == 0.0;
    hint(
        ui,
        r,
        if gpu {
            "GPU: 4x MSAA. Resolution, supersampling and 32-bit colour apply to the software renderer."
        } else {
            "Supersampling renders the 3D view at a higher resolution and averages it down."
        },
    );
}

pub(super) fn page_effects(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    let g1 = Rect::new(r.x, r.y, r.w, 92.0);
    group(ui, g1, "Post-processing");
    let ir = Rect::new(g1.x + 16.0, g1.y + 24.0, g1.w - 32.0, g1.h);
    combo_row(ui, o, ir, ir.y, "Colour grading", "mat_colormode", COLOR_NAMES);
    check_row(ui, o, ir.x, ir.y + 40.0, "Vignette", "mat_vignette");
    check_row(ui, o, ir.x + 190.0, ir.y + 40.0, "CRT scanlines", "mat_scanlines");
    check_row(ui, o, ir.x + 380.0, ir.y + 40.0, "Bloom (GPU)", "mat_bloom");

    let gl = Rect::new(r.x, g1.bottom() + 10.0, r.w, 176.0);
    group(ui, gl, "Camera (GPU)");
    let il = Rect::new(gl.x + 16.0, gl.y + 24.0, gl.w - 32.0, gl.h);
    check_row(ui, o, il.x, il.y, "Depth of field (autofocus)", "mat_dof");
    check_row(ui, o, il.x + 270.0, il.y, "Chromatic aberration", "mat_chromatic");
    check_row(
        ui,
        o,
        il.x,
        il.y + 62.0,
        "Filmic tone mapping (HDR lighting, ACES)",
        "mat_tonemap",
    );
    slider_row(
        ui,
        o,
        il,
        il.y + 90.0,
        "Exposure",
        "mat_exposure",
        0.25,
        4.0,
        0.05,
        &|v| format!("{:+.1} EV", libm::log2(v)),
    );
    slider_row(
        ui,
        o,
        il,
        il.y + 120.0,
        "Motion blur",
        "mat_motionblur",
        0.0,
        1.0,
        0.05,
        &|v| {
            if v <= 0.0 {
                "Off".into()
            } else {
                format!("{:.0}\u{b0} shutter", v * 360.0)
            }
        },
    );
    slider_row(
        ui,
        o,
        il,
        il.y + 28.0,
        "Aperture",
        "mat_dof_aperture",
        0.2,
        4.0,
        0.1,
        &|v| format!("f/{:.1}", 5.6 / v),
    );

    let g2 = Rect::new(r.x, gl.bottom() + 10.0, r.w, 112.0);
    group(ui, g2, "World detail");
    let (x0, y0) = (g2.x + 16.0, g2.y + 26.0);
    let col = ((g2.w - 32.0) / 4.0).floor();
    check_row(ui, o, x0, y0, "Sky and ground", "r_drawsky");
    check_row(ui, o, x0 + col, y0, "Airfield", "r_drawfield");
    check_row(ui, o, x0 + 2.0 * col, y0, "Ground grid", "r_drawgrid");
    check_row(ui, o, x0 + 3.0 * col, y0, "Aircraft", "r_drawaircraft");
    check_row(ui, o, x0, y0 + 26.0, "Shadows (GPU)", "r_shadows");
    check_row(ui, o, x0 + col, y0 + 26.0, "Mountains (GPU)", "sim_terrain");
    let iw = Rect::new(g2.x + 16.0, g2.y, g2.w - 32.0, g2.h);
    slider_row(ui, o, iw, y0 + 54.0, "Clouds (GPU)", "r_clouds", 0.0, 1.0, 0.05, &|v| {
        if v <= 0.0 {
            "Clear".into()
        } else {
            format!("{:.0}%", v * 100.0)
        }
    });
}

pub(super) fn page_sim(ui: &mut Ui, o: &mut OptionsDialog, e: &Engine, r: Rect, cmds: &mut Vec<String>) {
    let g0 = Rect::new(r.x, r.y, r.w, 172.0);
    group(ui, g0, "Game");
    let ir = Rect::new(g0.x + 16.0, g0.y + 24.0, g0.w - 32.0, g0.h);
    combo_row(ui, o, ir, ir.y, "Mode", "sim_mode", MODE_NAMES);
    let aircraft: Vec<&str> = crate::engine::game::AIRCRAFT_CHOICES
        .iter()
        .map(|n| if *n == "random" { "Random" } else { n })
        .collect();
    combo_row(ui, o, ir, ir.y + 36.0, "Aircraft", "sim_aircraft", &aircraft);
    combo_row(
        ui,
        o,
        ir,
        ir.y + 72.0,
        "Air-show formation",
        "sim_formation",
        FORMATION_NAMES,
    );
    combo_row(ui, o, ir, ir.y + 108.0, "Camera", "cam_mode", CAM_NAMES);

    let g1 = Rect::new(r.x, g0.bottom() + 14.0, r.w, 96.0);
    group(ui, g1, "Smoke");
    let ir = Rect::new(g1.x + 16.0, g1.y + 24.0, g1.w - 32.0, g1.h);
    combo_row(ui, o, ir, ir.y, "Smoke style", "smoke_style", SMOKE_NAMES);
    check_row(ui, o, ir.x, ir.y + 38.0, "Smoke trail", "r_drawsmoke");
    check_row(ui, o, ir.x + 190.0, ir.y + 38.0, "Wing-tip vapour", "r_drawvapor");

    let mut y = g1.bottom() + 16.0;
    slider_row(
        ui,
        o,
        r,
        y,
        "Simulation speed",
        "host_timescale",
        0.25,
        4.0,
        0.25,
        &|v| format!("{v:.2}x"),
    );
    y += 32.0;
    check_row(ui, o, r.x, y, "Flight assist", "sim_assist");
    check_row(
        ui,
        o,
        r.x + 170.0,
        y,
        "High-resolution clock (solo routines)",
        "host_hires_clock",
    );
    y += 34.0;
    let t = e.telemetry();
    ui.text(
        r.x,
        y,
        &format!(
            "Seed {}   ·   {}   ·   {}   ·   {:.1} s",
            e.seed, t.aircraft, t.maneuver, t.show_time
        ),
        FONT_NORMAL,
        OFF_WHITE,
    );
    let by = y + 22.0;
    let mut bx = r.x;
    let next = if e.sim_mode() == 1 { "Respawn" } else { "Next display" };
    if ui.button(id("sim-next"), Rect::new(bx, by, 128.0, 26.0), next, true) {
        cmds.push("nextshow".into());
    }
    bx += 136.0;
    if ui.button(id("sim-new"), Rect::new(bx, by, 110.0, 26.0), "New flight", true) {
        cmds.push("newflight".into());
    }
    bx += 118.0;
    let pl = if e.paused() { "Resume" } else { "Pause" };
    if ui.button(id("sim-pause"), Rect::new(bx, by, 96.0, 26.0), pl, true) {
        cmds.push("pause".into());
    }
    bx += 104.0;
    if e.sim_mode() == 1 && ui.button(id("sim-runway"), Rect::new(bx, by, 110.0, 26.0), "Runway start", true) {
        cmds.push("runway".into());
    }
}

pub(super) fn page_hud(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    let mut y = r.y;
    combo_row(ui, o, r, y, "FPS counter", "cl_showfps", FPS_NAMES);
    y += 36.0;
    combo_row(ui, o, r, y, "Performance graph", "cl_showperf", PERF_NAMES);
    y += 36.0;
    slider_row(ui, o, r, y, "UI scale", "ui_scale", 0.5, 2.0, 0.05, &|v| {
        format!("{:.0}%", v * 100.0)
    });
    y += 46.0;
    let col = r.x + (r.w * 0.5).round();
    check_row(ui, o, r.x, y, "Flight telemetry HUD", "hud_telemetry");
    check_row(ui, o, col, y, "Show key hints", "hud_hints");
    y += 30.0;
    check_row(ui, o, r.x, y, "Developer console (~)", "con_enable");
    check_row(ui, o, col, y, "Flight HUD when you fly", "hud_flight");

    let g = Rect::new(r.x, y + 40.0, r.w, 110.0);
    group(ui, g, "Mouse and gamepad");
    let ir = Rect::new(g.x + 16.0, g.y + 24.0, g.w - 32.0, g.h);
    slider_row(
        ui,
        o,
        ir,
        ir.y,
        "Camera sensitivity",
        "m_sensitivity",
        0.1,
        5.0,
        0.1,
        &|v| format!("{v:.1}"),
    );
    slider_row(
        ui,
        o,
        ir,
        ir.y + 32.0,
        "Stick dead zone",
        "joy_deadzone",
        0.0,
        0.5,
        0.01,
        &|v| format!("{:.0}%", v * 100.0),
    );
    check_row(ui, o, ir.x, ir.y + 66.0, "Invert gamepad pitch", "joy_invert");
}

pub(super) fn page_audio(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    let g = Rect::new(r.x, r.y, r.w, 76.0);
    group(ui, g, "Sound");
    let ir = Rect::new(g.x + 16.0, g.y + 24.0, g.w - 32.0, g.h);
    check_row(ui, o, ir.x, ir.y, "Engine and wind sound", "snd_enable");
    slider_row(ui, o, ir, ir.y + 28.0, "Volume", "snd_volume", 0.0, 1.0, 0.05, &|v| {
        format!("{:.0}%", v * 100.0)
    });
}

pub(super) fn page_keyboard(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    let list = Rect::new(r.x, r.y, r.w - 16.0, r.h - 40.0);
    ui.sunken(list, Rgba(34, 34, 34, 255));
    let head = Rect::new(list.x + 1.0, list.y + 1.0, list.w - 2.0, 22.0);
    ui.c.fill(head, Rgba(70, 70, 70, 255));
    ui.c.bevel(head, BEVEL_LIGHT.with_alpha(100), BEVEL_DARK);
    let kx = (list.w * 0.62).round();
    ui.text(head.x + 7.0, head.y + 4.0, "Action", FONT_NORMAL, WHITE);
    ui.c.vline(head.x + kx - 1.0, head.y + 3.0, 16.0, BEVEL_DARK);
    ui.text(head.x + kx + 6.0, head.y + 4.0, "Key", FONT_NORMAL, WHITE);

    let body = Rect::new(list.x + 1.0, head.bottom(), list.w - 2.0, list.h - 24.0);
    let row_h = 21.0;
    let content = cvar::ACTIONS.len() as f32 * row_h;
    let p = ui.s.ptr;
    if body.contains(p.pos) && p.wheel != 0.0 {
        o.scroll += p.wheel * row_h * 2.0;
    }
    let sb = Rect::new(list.right() + 2.0, list.y, 14.0, list.h);
    ui.scrollbar(id("kb-sb"), sb, content, body.h, &mut o.scroll);

    ui.c.set_clip(Some(body));
    for (i, (label, cmd, _)) in cvar::ACTIONS.iter().enumerate() {
        let y = body.y + i as f32 * row_h - o.scroll;
        if y + row_h < body.y || y > body.bottom() {
            continue;
        }
        let rr = Rect::new(body.x, y, body.w, row_h);
        let keys = o.binds.keys_for(cmd);
        let sel = o.selected == Some(i);
        let key_text = if sel && o.capturing {
            "< press a key >".to_string()
        } else if keys.is_empty() {
            String::new()
        } else {
            keys.iter().map(|k| cvar::key_name(*k)).collect::<Vec<_>>().join(", ")
        };
        let (clicked, dbl) = ui.row(id(cmd), rr, body, &[(0.0, label), (kx, &key_text)], sel);
        if clicked {
            o.selected = Some(i);
            o.capturing = dbl;
        }
    }
    ui.c.set_clip(None);

    let by = r.bottom() - 30.0;
    let has = o.selected.is_some();
    if ui.button(id("kb-edit"), Rect::new(r.x, by, 96.0, 26.0), "Edit Key", has) {
        o.capturing = true;
    }
    if ui.button(id("kb-clear"), Rect::new(r.x + 104.0, by, 96.0, 26.0), "Clear Key", has) {
        if let Some(i) = o.selected {
            for k in o.binds.keys_for(cvar::ACTIONS[i].1) {
                o.binds.unbind(k);
            }
        }
    }
    if ui.button(
        id("kb-def"),
        Rect::new(r.right() - 16.0 - 110.0, by, 110.0, 26.0),
        "Use Defaults",
        true,
    ) {
        o.binds = Binds::defaults();
    }
}

pub(super) fn page_world(ui: &mut Ui, o: &mut OptionsDialog, r: Rect) {
    // Select a quarter hour on a 24-hour strip. The colours indicate daylight,
    // independent of the weather profile selected below.
    let bar = Rect::new(r.x + 12.0, r.y + 33.0, r.w - 24.0, 56.0);
    ui.c.text(bar.x, r.y, "LOCAL TIME   /   24 H", Face::Mono, 14.0, MINT);
    let key = id("day-strip");
    ui.interact(key, bar);
    if ui.s.active == Some(key) {
        let fraction = ((ui.s.ptr.pos.0 - bar.x) / bar.w).clamp(0.0, 1.0);
        o.set("env_time", (fraction as f64 * 96.0).round() * 0.25);
    }
    let stops = [
        (0.0, Rgba::rgb(8, 15, 40)),
        (4.5, Rgba::rgb(42, 55, 98)),
        (6.0, Rgba::rgb(248, 153, 99)),
        (8.0, Rgba::rgb(126, 187, 219)),
        (12.0, Rgba::rgb(57, 138, 194)),
        (16.0, Rgba::rgb(126, 187, 219)),
        (18.0, Rgba::rgb(248, 136, 77)),
        (19.5, Rgba::rgb(55, 57, 105)),
        (24.0, Rgba::rgb(8, 15, 40)),
    ];
    let at = |hour: f32| bar.x + bar.w * hour / 24.0;
    for pair in stops.windows(2) {
        let [(a, l), (b, r)] = pair else { unreachable!() };
        ui.c.gradient_h(Rect::new(at(*a), bar.y, at(*b) - at(*a), bar.h), *l, *r);
    }
    for hour in 0..=24 {
        let x = at(hour as f32);
        let major = hour % 6 == 0;
        let len = if major { 13.0 } else { 6.0 };
        ui.c.vline(x, bar.bottom() - len, len, WHITE);
        if major {
            ui.text_centered(
                Rect::new(x - 14.0, bar.bottom() + 5.0, 28.0, 20.0),
                &format!("{hour:02}"),
                Face::Mono,
                14.0,
                OFF_WHITE,
            );
        }
    }
    let x = at(o.get("env_time") as f32);
    ui.c.fill(Rect::new(x - 1.0, bar.y, 2.0, bar.h), WHITE);
    ui.c.fill_poly(
        &[(x - 6.0, bar.y - 6.0), (x + 6.0, bar.y - 6.0), (x, bar.y + 3.0)],
        WHITE,
    );
    let y = r.y + 146.0;
    combo_row(
        ui,
        o,
        r,
        y,
        "Weather",
        "env_weather",
        &["Dynamic", "Clear", "Scattered", "Overcast", "Rain", "Fog"],
    );
    slider_row(ui, o, r, y + 40.0, "Start time", "env_time", 0.0, 24.0, 0.25, &|v| {
        format!("{:02}:{:02}", v as i32 % 24, (v.fract() * 60.0) as i32)
    });
    slider_row(
        ui,
        o,
        r,
        y + 80.0,
        "Minutes per day",
        "env_day_minutes",
        0.0,
        120.0,
        1.0,
        &|v| if v == 0.0 { "Hold".into() } else { format!("{v:.0}") },
    );
    hint(
        ui,
        Rect::new(r.x, y + 132.0, r.w, 25.0),
        "Dynamic weather changes cloud cover, rain and visibility over time.",
    );
    hint(
        ui,
        Rect::new(r.x, y + 158.0, r.w, 25.0),
        "Set day length to Hold to freeze the sun. Atmospheric effects require the GPU renderer.",
    );
}
