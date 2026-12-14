//! In-game overlays: flight HUD, telemetry, photo-mode panel, toasts, key
//! hints, FPS counter and performance graph.

use super::*;

/// Compact telemetry plate.
pub(super) fn hud_box(ui: &mut Ui, x: f32, y: f32, label: &str, value: &str, min_w: f32) -> f32 {
    let vs = 30.0;
    let lw = ui.c.measure(label, Face::Bold, 9.5);
    let vw = ui.c.measure(value, Face::Bold, vs);
    let w = (lw + vw + 34.0).max(min_w);
    let h = 50.0;
    ui.c.fill(Rect::new(x, y, w, h), HUD_BG);
    ui.c.outline(Rect::new(x, y, w, h), ORANGE);
    ui.c.text(x + 12.0, y + h - 20.0, label, Face::Bold, 12.0, ORANGE);
    ui.c.text_glow(x + w - vw - 12.0, y + 6.0, value, Face::Bold, vs, MINT, HUD_GLOW);
    w
}

pub(super) fn draw_telemetry(ui: &mut Ui, e: &Engine) {
    let (w, h) = ui.c.size();
    let t = e.telemetry();
    let y = h - 50.0 - 18.0;
    let mut x = 18.0;
    x += hud_box(ui, x, y, "ALT", &format!("{:.0}", t.position.y), 118.0) + 14.0;
    x += hud_box(ui, x, y, "HDG", &format!("{:03.0}", t.heading.round() % 360.0), 118.0) + 14.0;
    hud_box(ui, x, y, "RANGE", &format!("{:.0}", t.range), 130.0);

    // aircraft panel (bottom right, like the ammo counter)
    let name = t.aircraft.clone();
    let vw = ui.c.measure(&name, Face::Bold, 26.0);
    let sub = format!("{}  ·  {:.1}s", t.maneuver.to_uppercase(), t.show_time);
    let sw = ui.c.measure(&sub, Face::Bold, 9.5);
    let bw = vw.max(sw) + 28.0;
    let bx = w - bw - 18.0;
    ui.c.fill(Rect::new(bx, y, bw, 50.0), HUD_BG);
    ui.c.outline(Rect::new(bx, y, bw, 50.0), ORANGE);
    ui.c.text_glow(bx + 14.0, y + 5.0, &name, Face::Bold, 26.0, MINT, HUD_GLOW);
    ui.c.text(bx + 14.0, y + 34.0, &sub, Face::Bold, 9.5, MINT_DIM);

    // attitude strip above the right panel
    let s = format!("PITCH {:+.0}°   BANK {:+.0}°", t.pitch, t.bank);
    let aw = ui.c.measure(&s, Face::Bold, 9.5);
    ui.c.fill_round(Rect::new(w - aw - 18.0 - 24.0, y - 28.0, aw + 24.0, 20.0), 5.0, HUD_BG);
    ui.c.text(w - aw - 18.0 - 12.0, y - 24.0, &s, Face::Bold, 9.5, MINT_DIM);
}

/// Project a world direction into UI coordinates (None if behind).
pub(super) fn project_dir(ui: &Ui, v: &crate::sim::camera::View, d: crate::sim::math::V3) -> Option<(f32, f32)> {
    let (w, h) = ui.c.size();
    let l = v.att.to_body(d);
    if l.z <= 0.05 {
        return None;
    }
    let mag = (w as f64 / 2.0) / libm::tan((v.fov * 0.5).to_radians());
    Some((
        (w as f64 / 2.0 + l.x / l.z * mag) as f32,
        (h as f64 / 2.0 - l.y / l.z * mag) as f32,
    ))
}

/// After a crash: a flash, cinema bars, the cause and impact speed, and
/// how to fly again.
pub(super) fn draw_crash(ui: &mut Ui, e: &Engine, now: f64) {
    let Some((cause, speed, age)) = e.game.flight.crash else {
        return;
    };
    let (w, h) = ui.c.size();
    let age = age as f32;
    // the flash: white, then a red wash
    if age < 1.2 {
        let k = 1.0 - age / 1.2;
        let c = if age < 0.15 { WHITE } else { HUD_RED };
        ui.c.fill(Rect::new(0.0, 0.0, w, h), c.with_alpha((210.0 * k * k) as u8));
    }
    // cinema bars slide in
    let bars = (age / 0.6).min(1.0);
    let bh = (h * 0.12 * bars).round();
    ui.c.fill(Rect::new(0.0, 0.0, w, bh), INK);
    ui.c.fill(Rect::new(0.0, h - bh, w, bh), INK);
    if age < 0.5 {
        return;
    }
    let t = ((age - 0.5) / 0.4).min(1.0);
    let alpha = |c: Rgba| c.with_alpha((255.0 * t) as u8);
    let cx = w / 2.0;
    let cy = h * 0.42;
    // the banner
    let bw = 460.0f32.min(w - 40.0);
    let band = Rect::new(cx - bw / 2.0, cy - 50.0, bw, 100.0);
    ui.c.fill(band, INK.with_alpha((225.0 * t) as u8));
    ui.c.outline(band, alpha(HUD_RED));
    ui.c.outline(band.inset(-3.0), alpha(HUD_RED.with_alpha(120)));
    let blink = (now / 400.0) as i64 % 2 == 0;
    let stripe = alpha(if blink { HUD_RED } else { Rgba::rgb(120, 18, 8) });
    ui.stripes(Rect::new(band.x + 6.0, band.y + 6.0, bw - 12.0, 10.0), stripe);
    ui.stripes(Rect::new(band.x + 6.0, band.bottom() - 16.0, bw - 12.0, 10.0), stripe);
    let title = "CRASHED";
    let tw = ui.c.measure(title, Face::Display, 72.0);
    let lh = ui.c.line_height(Face::Display, 72.0);
    ui.c.text(
        cx - tw / 2.0,
        cy - lh / 2.0 + 2.0,
        title,
        Face::Display,
        72.0,
        alpha(WHITE),
    );
    // what happened
    let what = format!("{}   ·   IMPACT {:.0} KM/H", cause.text().to_uppercase(), speed * 3.6);
    ui.text_centered(
        Rect::new(0.0, band.bottom() + 12.0, w, 24.0),
        &what,
        Face::Bold,
        18.0,
        alpha(ORANGE),
    );
    // how to go on
    if age > 1.5 {
        let fly = e
            .binds
            .keys_for("nextshow")
            .first()
            .map(|k| cvar::key_name(*k))
            .unwrap_or_else(|| "N".into());
        let pulse = 0.6 + 0.4 * libm::sin(now / 300.0) as f32;
        let y = band.bottom() + 52.0;
        let parts = [(fly.as_str(), "FLY AGAIN"), ("ESC", "MENU")];
        let widths: Vec<f32> = parts
            .iter()
            .map(|(k, l)| ui.c.measure(k, Face::Bold, 10.5).max(10.0) + 12.0 + 8.0 + ui.c.measure(l, Face::Bold, 14.0))
            .collect();
        let gap = 34.0;
        let mut x = cx - (widths.iter().sum::<f32>() + gap) / 2.0;
        for ((k, l), wdt) in parts.iter().zip(&widths) {
            let kw = keycap(ui, x, y, k);
            ui.c.text(
                x + kw + 8.0,
                y + 2.0,
                l,
                Face::Bold,
                14.0,
                OFF_WHITE.with_alpha((255.0 * pulse) as u8),
            );
            x += wdt + gap;
        }
    }
}

/// The engine is shut down or starting: what to press, and the start's
/// progress.
fn draw_engine_panel(ui: &mut Ui, e: &Engine, engine: crate::sim::fdm::EngineState, cx: f32, y: f32, now: f64) {
    use crate::sim::fdm::{EngineState, START_SECONDS};
    let r = Rect::new(cx - 150.0, y, 300.0, 74.0);
    ui.c.fill(r, INK.with_alpha(215));
    let key = e
        .binds
        .keys_for("engine")
        .first()
        .map(|k| cvar::key_name(*k))
        .unwrap_or_else(|| "I".into());
    match engine {
        EngineState::Off => {
            let blink = (now / 450.0) as i64 % 2 == 0;
            ui.c.outline(r, if blink { HUD_RED } else { ORANGE });
            ui.c.text(r.x + 14.0, r.y + 8.0, "停止", Face::Mincho, 14.0, ORANGE);
            ui.text_centered(
                Rect::new(r.x, r.y + 4.0, r.w, 34.0),
                "ENGINE OFF",
                Face::Bold,
                28.0,
                WHITE,
            );
            let label = "START ENGINE";
            let kw = ui.c.measure(&key, Face::Bold, 10.5).max(10.0) + 12.0;
            let lw = ui.c.measure(label, Face::Bold, 14.0);
            let x = cx - (kw + 8.0 + lw) / 2.0;
            let pulse = 0.6 + 0.4 * libm::sin(now / 300.0) as f32;
            keycap(ui, x, r.y + 44.0, &key);
            ui.c.text(
                x + kw + 8.0,
                r.y + 46.0,
                label,
                Face::Bold,
                14.0,
                OFF_WHITE.with_alpha((255.0 * pulse) as u8),
            );
        }
        EngineState::Starting(t) => {
            let core = engine.core();
            ui.c.outline(r, ORANGE);
            ui.c.text(r.x + 14.0, r.y + 8.0, "推力", Face::Mincho, 14.0, ORANGE);
            ui.text_centered(
                Rect::new(r.x, r.y + 4.0, r.w, 34.0),
                "ENGINE START",
                Face::Bold,
                28.0,
                ORANGE,
            );
            let bar = Rect::new(r.x + 16.0, r.y + 46.0, r.w - 96.0, 14.0);
            ui.c.fill(bar, BEVEL_DARK);
            ui.c.fill(Rect::new(bar.x, bar.y, bar.w * core as f32, bar.h), ORANGE);
            // light-off at about a third of the way
            let lit = START_SECONDS * 0.35;
            ui.c.vline(
                bar.x + bar.w * EngineState::Starting(lit).core() as f32,
                bar.y - 3.0,
                bar.h + 6.0,
                OFF_WHITE,
            );
            let status = if t < lit { "CRANK" } else { "LIGHT" };
            ui.c.text(bar.right() + 10.0, bar.y - 2.0, status, Face::Mono, 14.0, MINT);
        }
        EngineState::Running => {}
    }
}

/// The flight HUD: pitch ladder and flight-path marker (cockpit and chase
/// views), airspeed, altitude, heading, throttle, g and warnings.
pub(super) fn draw_flight_hud(ui: &mut Ui, e: &Engine, now: f64) {
    use crate::sim::math::v3;
    let f = e.game.flight;
    let (w, h) = ui.c.size();
    let green = MINT;
    let dim = MINT_DIM;
    let cam = e.get("cam_mode") as usize;
    // PULL UP: the screen edges pulse red (under the instruments)
    let pull_up = f.pull_up();
    if pull_up {
        let pulse = 0.5 + 0.5 * libm::cos(now / 250.0 * std::f64::consts::PI) as f32;
        let a = (70.0 + 110.0 * pulse) as u8;
        let edge = HUD_RED.with_alpha(a);
        let clear = HUD_RED.with_alpha(0);
        let b = (w.min(h) * 0.16).round();
        ui.c.gradient_v(Rect::new(0.0, 0.0, w, b), edge, clear);
        ui.c.gradient_v(Rect::new(0.0, h - b, w, b), clear, edge);
        ui.c.gradient_h(Rect::new(0.0, b, b, h - 2.0 * b), edge, clear);
        ui.c.gradient_h(Rect::new(w - b, b, b, h - 2.0 * b), clear, edge);
    }
    if let (Some(v), true) = (e.game.view, cam == 1 || cam == 2) {
        // pitch ladder around the nose
        let hd = f.heading.to_radians();
        let right = v3(libm::cos(hd), 0.0, -libm::sin(hd));
        let c = (w / 2.0, h / 2.0);
        let clip = Rect::new(c.0 - w * 0.22, c.1 - h * 0.3, w * 0.44, h * 0.6);
        ui.c.set_clip(Some(clip));
        let mut p = -90i32;
        while p <= 90 {
            if (p as f64 - f.pitch).abs() < 30.0 {
                let pr = (p as f64).to_radians();
                let d = v3(
                    libm::sin(hd) * libm::cos(pr),
                    libm::sin(pr),
                    libm::cos(hd) * libm::cos(pr),
                );
                let half = if p == 0 { 0.16 } else { 0.07 };
                let gap = if p == 0 { 0.0 } else { 0.025 };
                for side in [-1.0, 1.0] {
                    let a = project_dir(ui, &v, d + right * (side * gap));
                    let b = project_dir(ui, &v, d + right * (side * half));
                    if let (Some(a), Some(b)) = (a, b) {
                        let point = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                        let pieces = if p < 0 { 4 } else { 1 };
                        for k in 0..pieces {
                            let u = point(k as f32 / pieces as f32);
                            let v = point((k as f32 + if p < 0 { 0.62 } else { 1.0 }) / pieces as f32);
                            ui.c.line(u, v, 3.0, HUD_BG);
                            ui.c.line(u, v, 1.4, green);
                        }
                        if p != 0 && side > 0.0 {
                            ui.c.text(b.0 + 4.0, b.1 - 6.0, &format!("{p:+}"), Face::Mono, 12.0, green);
                        }
                    }
                }
            }
            p += 10;
        }
        ui.c.set_clip(None);
        // flight-path marker
        if let Some((x, y)) = project_dir(ui, &v, f.vel_dir) {
            let r = 6.0;
            let n = 14;
            for i in 0..n {
                let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
                let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
                ui.c.line(
                    (x + r * libm::cosf(a0), y + r * libm::sinf(a0)),
                    (x + r * libm::cosf(a1), y + r * libm::sinf(a1)),
                    1.6,
                    green,
                );
            }
            ui.c.line((x - r - 9.0, y), (x - r, y), 1.6, green);
            ui.c.line((x + r, y), (x + r + 9.0, y), 1.6, green);
            ui.c.line((x, y - r), (x, y - r - 6.0), 1.6, green);
        }
        // boresight
        if let Some((x, y)) = project_dir(ui, &v, f.nose.f) {
            ui.c.line((x - 12.0, y), (x - 5.0, y + 5.0), 1.4, dim);
            ui.c.line((x - 5.0, y + 5.0), (x, y), 1.4, dim);
            ui.c.line((x, y), (x + 5.0, y + 5.0), 1.4, dim);
            ui.c.line((x + 5.0, y + 5.0), (x + 12.0, y), 1.4, dim);
        }
    }
    // Scales roll continuously past the fixed centre indices.
    let glass = INK.with_alpha(201);
    let cy = h * 0.5;
    for (left, value, increment, label, aux) in [
        (true, f.speed * 3.6, 10.0, "KM/H", format!("M {:.2}", f.mach)),
        (false, f.alt, 20.0, "ALT M", format!("{:+.0} M/S", f.climb)),
    ] {
        let x = if left { w * 0.085 } else { w * 0.915 };
        let dir = if left { 1.0 } else { -1.0 };
        let edge = x + dir * 37.0;
        let tape = Rect::new(x - 38.0, cy - 139.0, 76.0, 278.0);
        ui.c.fill(tape, glass);
        ui.c.outline(tape, ORANGE);
        let header = Rect::new(tape.x, tape.y, tape.w, 25.0);
        ui.c.fill(header, ORANGE);
        ui.text_in(header, 4.0, if left { "速度" } else { "高度" }, Face::Mincho, 14.0, INK);
        ui.text_in(header, 38.0, label, Face::Bold, 14.0, INK);
        ui.c.vline(edge, cy - 109.0, 218.0, ORANGE);
        let mark = value / increment;
        for n in -6..=6 {
            let k = mark.floor() as i32 + n;
            let y = cy + (mark - k as f64) as f32 * 19.0;
            if (y - cy).abs() > 109.0 || (k < 0 && left) {
                continue;
            }
            let major = k % 5 == 0;
            let len = if major { 14.0 } else { 7.0 };
            ui.c.line((edge, y), (edge - dir * len, y), 1.3, ORANGE);
            if major {
                ui.text_centered(
                    Rect::new(x - 32.0 - dir * 6.0, y - 10.0, 64.0, 20.0),
                    &format!("{:.0}", k as f64 * increment),
                    Face::Mono,
                    14.0,
                    green,
                );
            }
        }
        let index = Rect::new(x - 41.0, cy - 17.0, 82.0, 34.0);
        ui.c.fill(index, INK);
        ui.c.outline(index, ORANGE);
        ui.text_centered(index, &format!("{value:.0}"), Face::Mono, 25.0, MINT);
        ui.c.hline(tape.x, cy + 110.0, tape.w, ORANGE);
        ui.text_centered(
            Rect::new(tape.x, cy + 113.0, tape.w, 24.0),
            &aux,
            Face::Mono,
            14.0,
            OFF_WHITE,
        );
    }
    let cx = w * 0.5;
    let compass = Rect::new(cx - 159.0, 15.0, 318.0, 40.0);
    ui.c.fill(compass, glass);
    ui.c.outline(compass, ORANGE);
    let heading = f.heading as f32;
    for k in -6..=6 {
        let deg = (heading / 5.0).floor() as i32 * 5 + k * 5;
        let x = cx + (deg as f32 - heading) * 5.0;
        if (x - cx).abs() > 145.0 {
            continue;
        }
        ui.c.vline(x, 42.0, if deg % 10 == 0 { 10.0 } else { 5.0 }, green);
        if deg % 10 == 0 {
            ui.text_centered(
                Rect::new(x - 19.0, 18.0, 38.0, 23.0),
                &format!("{:03}", deg.rem_euclid(360)),
                Face::Mono,
                14.0,
                green,
            );
        }
    }
    let hdg = Rect::new(cx - 26.0, 15.0, 52.0, 40.0);
    ui.c.fill(hdg, ORANGE);
    ui.text_centered(
        hdg,
        &format!("{:03}", (heading.round() as i32).rem_euclid(360)),
        Face::Mono,
        23.0,
        INK,
    );
    let by = h - 68.0 - if e.on("hud_telemetry") { 64.0 } else { 0.0 };
    let strip = Rect::new(18.0, by, 378.0, 50.0);
    ui.c.fill(strip, glass);
    ui.c.outline(strip, ORANGE);
    ui.c.text(26.0, by + 3.0, "推力", Face::Mincho, 14.0, ORANGE);
    ui.c.text(61.0, by + 4.0, "THR", Face::Bold, 14.0, ORANGE);
    use crate::sim::fdm::EngineState;
    let (readout, rcol) = match f.engine {
        EngineState::Running => (format!("{:3.0}%", 100.0 * f.throttle), MINT),
        EngineState::Off => (" OFF".to_string(), HUD_RED),
        EngineState::Starting(_) => ("STRT".to_string(), ORANGE),
    };
    ui.c.text(110.0, by + 4.0, &readout, Face::Mono, 16.0, rcol);
    // while starting the bars show the core winding up (orange)
    let (level, starting) = match f.engine {
        EngineState::Starting(_) => (f.engine.core(), true),
        _ => (f.throttle, false),
    };
    for k in 0..22 {
        let col = if k as f64 + 0.5 > level * 22.0 {
            BEVEL_DARK
        } else if starting || k >= 19 {
            ORANGE
        } else {
            MINT
        };
        ui.c.fill(Rect::new(27.0 + k as f32 * 5.5, by + 27.0, 4.0, 14.0), col);
    }
    for (i, (label, readout)) in [
        ("G LOAD", format!("{:+.1}", f.nz)),
        ("AOA", format!("{:+.1}", f.alpha.to_degrees())),
        ("LOCAL", e.environment.clock()),
    ]
    .iter()
    .enumerate()
    {
        let x = 157.0 + i as f32 * 79.0;
        ui.c.vline(x, by, 50.0, BEVEL_LIGHT);
        ui.text_centered(Rect::new(x, by + 2.0, 79.0, 18.0), label, Face::Bold, 14.0, ORANGE);
        ui.text_centered(Rect::new(x, by + 19.0, 79.0, 27.0), readout, Face::Mono, 21.0, MINT);
    }
    // warnings
    let blink = (now / 300.0) as i64 % 2 == 0;
    let mut warn = Vec::new();
    if f.stalled {
        warn.push("STALL");
    }
    if pull_up {
        warn.push("PULL UP");
    }
    for (i, t) in warn.iter().enumerate() {
        if *t == "PULL UP" {
            // a big banner that flashes red / black, with chevrons
            // climbing above it
            let fast = (now / 125.0) as i64 % 2 == 0;
            let alert = Rect::new(cx - 150.0, h * 0.62 + i as f32 * 40.0, 300.0, 56.0);
            ui.c.fill(alert, if fast { HUD_RED } else { INK });
            ui.c.outline(alert, WHITE);
            ui.c.outline(alert.inset(-3.0), HUD_RED);
            let stripe = if fast { INK } else { HUD_RED };
            for x in [alert.x + 5.0, alert.right() - 55.0] {
                ui.stripes(Rect::new(x, alert.y + 5.0, 50.0, 46.0), stripe);
            }
            ui.text_centered(alert, t, Face::Bold, 40.0, WHITE);
            let rise = ((now / 600.0).fract()) as f32;
            for k in 0..3 {
                let y = alert.y - 18.0 - (k as f32 + rise) * 26.0;
                let fade = 1.0 - (k as f32 + rise) / 3.0;
                let c = HUD_RED.with_alpha((255.0 * fade) as u8);
                let (hw, th) = (34.0, 9.0);
                ui.c.fill_poly(
                    &[(cx - hw, y + 14.0), (cx, y), (cx, y + th), (cx - hw, y + 14.0 + th)],
                    c,
                );
                ui.c.fill_poly(
                    &[(cx + hw, y + 14.0), (cx, y), (cx, y + th), (cx + hw, y + 14.0 + th)],
                    c,
                );
            }
            continue;
        }
        let alert = Rect::new(cx - 96.0, h * 0.64 + i as f32 * 40.0, 192.0, 36.0);
        ui.c.fill(alert, INK);
        ui.c.outline(alert, HUD_RED);
        let color = if blink { HUD_RED } else { Rgba::rgb(155, 24, 8) };
        for x in [alert.x + 4.0, alert.right() - 44.0] {
            ui.stripes(Rect::new(x, alert.y + 4.0, 40.0, 28.0), color);
        }
        ui.text_centered(alert, t, Face::Bold, 26.0, WHITE);
    }
    if f.engine != EngineState::Running && f.crash.is_none() && warn.is_empty() {
        draw_engine_panel(ui, e, f.engine, cx, h * 0.7, now);
    }
    let mut tags = Vec::new();
    if f.smoke {
        tags.push("SMOKE");
    }
    if f.on_ground {
        tags.push("GEAR DOWN");
    }
    let mut tx = w - 18.0;
    for t in tags {
        let tw = ui.c.measure(t, Face::Bold, 10.5) + 20.0;
        tx -= tw;
        ui.c.fill_round(Rect::new(tx, by + 26.0, tw, 24.0), 5.0, HUD_BG);
        ui.c.text(tx + 10.0, by + 31.0, t, Face::Bold, 10.5, green);
        tx -= 8.0;
    }
}

impl Shell {
    /// Photo mode: lens and camera controls along the bottom (they hide
    /// while the pointer is away from them).
    pub(super) fn draw_photo(&mut self, ui: &mut Ui, e: &Engine, cmds: &mut Vec<String>) {
        let (w, h) = ui.c.size();
        let pw = 640.0f32.min(w - 24.0);
        let ph = 128.0;
        let r = Rect::new((w - pw) / 2.0, h - ph - 16.0, pw, ph);
        let near = ui.s.ptr.pos.1 > h - ph - 90.0 || ui.s.active.is_some();
        let t = ui.s.anim(id("photo-panel"), near, 8.0);
        let title = "PHOTO MODE   ·   drag to orbit   ·   wheel to zoom   ·   Esc to finish";
        let tw = ui.c.measure(title, Face::Bold, 11.0);
        ui.c.fill_round(Rect::new((w - tw) / 2.0 - 14.0, 14.0, tw + 28.0, 28.0), 6.0, HUD_BG);
        ui.c.text((w - tw) / 2.0, 20.0, title, Face::Bold, 11.0, OFF_WHITE);
        if t <= 0.01 {
            return;
        }
        let saved = ui.c.opacity;
        ui.c.opacity = saved * t;
        ui.c.fill(r, FRAME_BG);
        ui.c.outline(r, ORANGE);
        let col = |i: usize| r.x + 16.0 + i as f32 * (pw - 32.0) / 2.0;
        let sw = (pw - 32.0) / 2.0 - 150.0;
        let mut row = |ui: &mut Ui,
                       i: usize,
                       y: f32,
                       label: &str,
                       name: &str,
                       lo: f64,
                       hi: f64,
                       step: f64,
                       fmt: &dyn Fn(f64) -> String| {
            let x = col(i);
            ui.text(x, y + 4.0, label, FONT_NORMAL, OFF_WHITE);
            let mut v = e.get(name);
            if ui.slider(
                id(name).wrapping_add(7),
                Rect::new(x + 86.0, y + 2.0, sw, 22.0),
                lo,
                hi,
                step,
                &mut v,
            ) {
                cmds.push(format!("{name} {v}"));
            }
            ui.text(x + 92.0 + sw, y + 4.0, &fmt(v), FONT_NORMAL, WHITE);
        };
        let y0 = r.y + 14.0;
        row(ui, 0, y0, "Aperture", "mat_dof_aperture", 0.2, 4.0, 0.05, &|v| {
            format!("f/{:.1}", 2.8 / v)
        });
        row(ui, 1, y0, "Exposure", "mat_exposure", 0.25, 4.0, 0.05, &|v| {
            format!("{:+.1} EV", libm::log2(v))
        });
        row(ui, 0, y0 + 32.0, "Focus", "mat_dof_focus", 0.0, 1500.0, 5.0, &|v| {
            if v <= 0.0 {
                "Auto".into()
            } else {
                format!("{v:.0} m")
            }
        });
        row(ui, 1, y0 + 32.0, "Lens", "cam_fov", 0.0, 100.0, 1.0, &|v| {
            if v <= 0.0 {
                "Auto".into()
            } else {
                // 35 mm equivalent focal length
                format!("{:.0} mm", 18.0 / libm::tan((v * 0.5).to_radians()))
            }
        });
        let by = y0 + 70.0;
        let mut dof = e.on("mat_dof");
        if ui.checkbox(id("photo-dof"), col(0), by + 4.0, "Depth of field", &mut dof) {
            cmds.push(format!("mat_dof {}", dof as i32));
        }
        let cam = e.get("cam_mode") as usize;
        let mut bx = col(1);
        for (label, c) in [("Orbit", 3usize), ("Free", 4)] {
            let lbl = if cam == c {
                format!("[{label}]")
            } else {
                label.to_string()
            };
            if ui.button(id(label).wrapping_add(99), Rect::new(bx, by, 78.0, 26.0), &lbl, true) {
                cmds.push(format!("cam_mode {c}"));
            }
            bx += 86.0;
        }
        if ui.button(
            id("photo-done"),
            Rect::new(r.right() - 16.0 - 90.0, by, 90.0, 26.0),
            "Done",
            true,
        ) {
            cmds.push("photomode".into());
        }
        ui.c.opacity = saved;
    }
}

pub(super) fn draw_toast(ui: &mut Ui, e: &Engine, now: f64) {
    let Some((msg, t0)) = e.toast() else { return };
    let age = (now - t0) / 1000.0;
    if !(0.0..2.4).contains(&age) {
        return;
    }
    let a = ((2.4 - age) / 0.5).min(age / 0.12).clamp(0.0, 1.0) as f32;
    let saved = ui.c.opacity;
    ui.c.opacity *= a;
    let tw = ui.c.measure(msg, Face::Bold, 13.0);
    let r = Rect::new(18.0, 18.0, tw + 28.0, 32.0);
    ui.c.fill(r, HUD_BG);
    ui.c.outline(r, ORANGE);
    ui.c.fill(Rect::new(r.x, r.y, 4.0, r.h), ORANGE);
    ui.c.text(r.x + 15.0, r.y + 8.0, msg, Face::Bold, 13.0, MINT);
    ui.c.opacity = saved;
}

pub(super) fn draw_paused(ui: &mut Ui, now: f64) {
    let (w, _) = ui.c.size();
    let pulse = 0.8 + 0.2 * libm::sin(now * 0.003) as f32;
    let r = Rect::new(w * 0.5 - 87.0, 67.0, 174.0, 30.0);
    ui.c.fill(r, INK);
    ui.c.outline(r, ORANGE);
    ui.stripes(Rect::new(r.x + 4.0, r.y + 4.0, 36.0, 22.0), ORANGE.mul_alpha(pulse));
    ui.text_in(r, 44.0, "一時停止", Face::Mincho, 15.0, ORANGE);
    ui.text_in(r, 112.0, "PAUSED", Face::Bold, 17.0, ORANGE);
}

pub(super) fn keycap(ui: &mut Ui, x: f32, y: f32, k: &str) -> f32 {
    let kw = ui.c.measure(k, Face::Bold, 10.5).max(10.0) + 12.0;
    let r = Rect::new(x, y, kw, 20.0);
    ui.c.fill(r, INK);
    ui.c.outline(r, ORANGE);
    let tw = ui.c.measure(k, Face::Bold, 10.5);
    ui.c.text(x + (kw - tw) / 2.0, y + 3.5, k, Face::Bold, 10.5, MINT);
    kw
}

pub(super) fn draw_hints(ui: &mut Ui, e: &Engine) {
    let (w, h) = ui.c.size();
    let key = |cmd: &str| e.binds.keys_for(cmd).first().map(|k| cvar::key_name(*k));
    let mut items: Vec<(String, &str)> = vec![("ESC".into(), "Menu")];
    if e.on("con_enable") {
        items.push(("`".into(), "Console"));
    }
    let list: &[(&str, &str)] = match e.sim_mode() {
        1 => &[
            ("+pitchdown", "Fly"),
            ("+throttleup", "Throttle"),
            ("smoke", "Smoke"),
            ("engine", "Engine"),
            ("incrementvar cam_mode 0 5 1", "Camera"),
            ("photomode", "Photo"),
            ("nextshow", "Respawn"),
        ],
        _ => &[
            ("incrementvar cl_showfps 0 2 1", "FPS"),
            ("incrementvar smoke_style 0 3 1", "Smoke"),
            ("incrementvar cam_mode 0 5 1", "Camera"),
            ("pause", "Pause"),
            ("nextshow", "Next"),
            ("incrementvar sim_mode 0 1 1", "Mode"),
        ],
    };
    for (cmd, what) in list {
        if let Some(k) = key(cmd) {
            let k = if *cmd == "+pitchdown" { "ARROWS".to_string() } else { k };
            items.push((k, what));
        }
    }
    // measure
    let mut total = 0.0;
    for (k, what) in &items {
        total += ui.c.measure(k, Face::Bold, 10.5).max(10.0) + 12.0 + 6.0;
        total += ui.c.measure(what, Face::Bold, 11.0) + 16.0;
    }
    let bw = total + 16.0;
    let mut y = h - 52.0;
    if e.on("hud_telemetry") {
        y -= 64.0;
    }
    if e.game.flight.player && e.on("hud_flight") {
        y -= 58.0;
    }
    let r = Rect::new(((w - bw) / 2.0).max(4.0), y, bw, 30.0);
    ui.c.fill(r, HUD_BG);
    ui.c.outline(r, BEVEL_LIGHT);
    let mut x = r.x + 12.0;
    for (k, what) in &items {
        x += keycap(ui, x, r.y + 5.0, k) + 6.0;
        x += ui.c.text(x, r.y + 7.5, what, Face::Bold, 11.0, MINT_DIM) + 16.0;
    }
}

pub(super) fn fps_color(fps: f32) -> Rgba {
    if fps >= 50.0 {
        GRAPH_GOOD
    } else if fps >= 28.0 {
        GRAPH_OK
    } else {
        GRAPH_BAD
    }
}

pub(super) fn shadow_text(ui: &mut Ui, x: f32, y: f32, t: &str, face: Face, size: f32, c: Rgba) {
    ui.c.text(x + 1.0, y + 1.0, t, face, size, Rgba(0, 0, 0, 200));
    ui.c.text(x, y, t, face, size, c);
}

/// Which HUD overlay an offset in `Shell::overlay_off` belongs to.
pub(super) const OV_FPS: usize = 0;
pub(super) const OV_PERF: usize = 1;
pub(super) const OV_LEGEND: usize = 2;
pub(super) const OV_CARD: usize = 3;

/// A faint frame while the pointer is over a movable overlay.
fn grab_hint(ui: &mut Ui, wid: u64, r: Rect) {
    if ui.grabbed_or_hovered(wid, r) {
        ui.c.outline(r, OFF_WHITE.with_alpha(120));
    }
}

pub(super) fn draw_fps(ui: &mut Ui, e: &Engine, off: &mut [(f32, f32); 4]) {
    let mode = e.get("cl_showfps") as i32;
    if mode == 0 {
        return;
    }
    let (w, _) = ui.c.size();
    let m = &e.metrics;
    let main = format!("{:.0} fps", m.fps);
    let tw = ui.c.measure(&main, Face::Bold, 14.0);
    let sub = format!("{:.1} ms  ·  min {:.1}  max {:.1}", m.avg_ms, m.min_ms, m.max_ms);
    let sw = if mode >= 2 {
        ui.c.measure(&sub, Face::Regular, 11.0)
    } else {
        0.0
    };
    let bw = tw.max(sw) + 10.0;
    let home = Rect::new(w - bw - 9.0, 7.0, bw, if mode >= 2 { 40.0 } else { 23.0 });
    let wid = id("overlay-fps");
    let r = ui.movable(wid, home, &mut off[OV_FPS]);
    grab_hint(ui, wid, r);
    shadow_text(
        ui,
        r.right() - 5.0 - tw,
        r.y + 3.0,
        &main,
        Face::Bold,
        14.0,
        fps_color(m.fps),
    );
    if mode >= 2 {
        shadow_text(
            ui,
            r.right() - 5.0 - sw,
            r.y + 22.0,
            &sub,
            Face::Regular,
            11.0,
            OFF_WHITE,
        );
    }
}

/// The top of the performance panel: below the FPS counter's lines.
fn perf_top(e: &Engine) -> f32 {
    if e.get("cl_showfps") >= 2.0 {
        50.0
    } else if e.get("cl_showfps") >= 1.0 {
        34.0
    } else {
        12.0
    }
}

const PERF_GRAPH_H: f32 = 64.0;

fn perf_height(e: &Engine) -> f32 {
    let lines = if e.get("cl_showperf") >= 2.0 { 6 } else { 1 };
    PERF_GRAPH_H + 16.0 + 16.0 * lines as f32 + 10.0
}

/// Where the shortcut legend's top-right corner goes: (right margin, top).
/// Beside the performance panel when it is open (below it the legend would
/// cover the altitude tape), below the FPS counter, else in the corner.
fn legend_corner(e: &Engine, off: &[(f32, f32); 4]) -> (f32, f32) {
    let home = |i: usize| off[i] == (0.0, 0.0);
    if e.get("cl_showperf") > 0.0 && home(OV_PERF) {
        (12.0 + PERF_W + 8.0, perf_top(e))
    } else if e.get("cl_showfps") >= 1.0 && home(OV_FPS) {
        (12.0, perf_top(e))
    } else {
        (18.0, 14.0)
    }
}

const PERF_W: f32 = 300.0;

/// The bottom of the frame-rate overlays in the top-right corner (0 when
/// neither is shown there), for screens that lay themselves out below them.
pub(super) fn corner_overlays_bottom(e: &Engine, off: &[(f32, f32); 4]) -> f32 {
    let home = |i: usize| off[i] == (0.0, 0.0);
    let mut b: f32 = 0.0;
    if e.get("cl_showfps") >= 1.0 && home(OV_FPS) {
        b = perf_top(e) - 4.0;
    }
    if e.get("cl_showperf") > 0.0 && home(OV_PERF) {
        let top = if home(OV_FPS) { perf_top(e) } else { 12.0 };
        b = b.max(top + perf_height(e));
    }
    b
}

pub(super) fn draw_perf(ui: &mut Ui, e: &Engine, off: &mut [(f32, f32); 4]) {
    let detailed = e.get("cl_showperf") >= 2.0;
    let (w, _) = ui.c.size();
    let m = &e.metrics;
    let pw = PERF_W;
    let gh = PERF_GRAPH_H;
    let top = if off[OV_FPS] == (0.0, 0.0) { perf_top(e) } else { 12.0 };
    let wid = id("overlay-perf");
    let r = ui.movable(
        wid,
        Rect::new(w - pw - 12.0, top, pw, perf_height(e)),
        &mut off[OV_PERF],
    );
    ui.c.fill(r, HUD_BG);
    ui.c.outline(
        r,
        if ui.grabbed_or_hovered(wid, r) {
            OFF_WHITE
        } else {
            ORANGE
        },
    );

    // graph: stacked bars per frame, 0..50 ms
    let g = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, gh);
    ui.c.fill(g, Rgba(0, 0, 0, 90));
    let scale = gh / 50.0;
    for (ms, lbl) in [(16.67_f32, "60"), (33.33, "30")] {
        let y = g.bottom() - ms * scale;
        ui.c.hline(g.x, y, g.w, Rgba(255, 255, 255, 50));
        ui.c.text(g.x + 2.0, y - 11.0, lbl, Face::Regular, 9.0, Rgba(255, 255, 255, 110));
    }
    let n = m.len();
    let bars = (g.w as usize).min(metrics_cap());
    let bw = g.w / bars as f32;
    let skip = n.saturating_sub(bars);
    for (i, s) in m.iter().skip(skip).enumerate() {
        let x = g.x + (bars - (n - skip) + i) as f32 * bw;
        let mut y = g.bottom();
        let mut seg = |ms: f32, c: Rgba| {
            let hgt = (ms * scale).min(y - g.y).max(0.0);
            if hgt > 0.0 {
                ui.c.fill(Rect::new(x, y - hgt, bw.max(1.0), hgt), c);
                y -= hgt;
            }
        };
        seg(s.sim_ms, Rgba(255, 150, 30, 230));
        seg(s.post_ms, Rgba(60, 190, 255, 230));
        seg(s.ui_ms, Rgba(190, 110, 255, 230));
        let rest = (s.frame_ms - s.sim_ms - s.post_ms - s.ui_ms).max(0.0);
        seg(rest, fps_color(1000.0 / s.frame_ms.max(0.1)).with_alpha(90));
    }

    let mut y = g.bottom() + 6.0;
    let fs = 11.0;
    let line = |ui: &mut Ui, y: &mut f32, t: &str, c: Rgba| {
        ui.c.text(r.x + 10.0, *y, t, Face::Regular, fs, c);
        *y += 16.0;
    };
    let last = m.latest();
    line(
        ui,
        &mut y,
        &format!("{:.0} fps   {:.1} ms   1% low {:.0}", m.fps, m.avg_ms, m.low1_fps),
        fps_color(m.fps),
    );
    if detailed {
        // legend + timings
        let mut x = r.x + 10.0;
        for (c, t) in [
            (Rgba(255, 150, 30, 255), format!("sim+3D {:.2}", last.sim_ms)),
            (Rgba(60, 190, 255, 255), format!("post {:.2}", last.post_ms)),
            (Rgba(190, 110, 255, 255), format!("ui {:.2} ms", last.ui_ms)),
        ] {
            ui.c.fill(Rect::new(x, y + 3.0, 8.0, 8.0), c);
            x += 12.0;
            x += ui.c.text(x, y, &t, Face::Regular, fs, OFF_WHITE) + 12.0;
        }
        y += 16.0;
        let (rw, rh) = e.render_dims();
        let (sw, sh) = e.size();
        line(
            ui,
            &mut y,
            &if e.gpu_mode() {
                format!("GPU {}  {sw}×{sh}  cpu threads {}", e.gpu_info, crate::par::threads())
            } else {
                format!(
                    "software  render {rw}×{rh}  display {sw}×{sh}  threads {}",
                    crate::par::threads()
                )
            },
            OFF_WHITE,
        );
        let t = e.telemetry();
        line(
            ui,
            &mut y,
            &format!(
                "sim {:.2}x{}   frames {}   scratch fail {}",
                e.sim_speed(),
                if e.paused() { " (paused)" } else { "" },
                e.fb.frames,
                e.fb.gfx.r.tmp.failures
            ),
            OFF_WHITE,
        );
        line(
            ui,
            &mut y,
            &format!(
                "seed {}   {}   {}   smoke nodes {}",
                e.seed, t.aircraft, t.maneuver, t.smoke_nodes
            ),
            OFF_WHITE,
        );
        line(
            ui,
            &mut y,
            &format!(
                "pos {:.0} {:.0} {:.0}   range {:.0}   focus {:.0}",
                t.position.x,
                t.position.y,
                t.position.z,
                t.range,
                e.focus_distance()
            ),
            DULL_WHITE,
        );
    }
}

pub(super) fn metrics_cap() -> usize {
    crate::engine::metrics::HISTORY
}

/// Always-on key legend in the top-right corner: the next display in the
/// air show, the flight controls in free flight (the hint strip fades).
pub(super) fn draw_shortcuts(ui: &mut Ui, e: &Engine, off: &mut [(f32, f32); 4]) {
    let (w, _) = ui.c.size();
    // the shortest key bound to a command ("W" rather than "UPARROW"),
    // but not one that many keyboards lack (Macs have no PgUp / PgDn)
    let key = |cmd: &str| {
        e.binds
            .keys_for(cmd)
            .iter()
            .map(|k| cvar::key_name(*k))
            .min_by_key(|n| {
                (
                    matches!(n.as_str(), "PGUP" | "PGDN" | "HOME" | "END" | "INS" | "DEL"),
                    n.len(),
                )
            })
    };
    let pair = |a: &str, b: &str| match (key(a), key(b)) {
        (Some(a), Some(b)) => Some(format!("{a}/{b}")),
        (a, b) => a.or(b),
    };
    let rows: Vec<(Option<String>, &str)> = if e.sim_mode() == 0 {
        vec![(key("nextshow"), "NEXT DISPLAY")]
    } else {
        vec![
            (pair("+pitchdown", "+pitchup"), "PITCH"),
            (pair("+rollleft", "+rollright"), "ROLL"),
            (pair("+yawleft", "+yawright"), "RUDDER"),
            (pair("+throttleup", "+throttledown"), "THROTTLE"),
            (key("engine"), "ENGINE"),
            (key("nextshow"), "RESPAWN"),
        ]
    };
    let rows: Vec<(String, &str)> = rows.into_iter().filter_map(|(k, l)| k.map(|k| (k, l))).collect();
    if rows.is_empty() {
        return;
    }
    let lw = rows
        .iter()
        .map(|(_, l)| ui.c.measure(l, Face::Bold, 12.0))
        .fold(0.0, f32::max);
    let kw = rows
        .iter()
        .map(|(k, _)| ui.c.measure(k, Face::Bold, 10.5).max(10.0) + 12.0)
        .fold(0.0, f32::max);
    let bw = kw + lw + 30.0;
    let (right, top) = legend_corner(e, off);
    let home = Rect::new(w - bw - right, top, bw, 6.0 + rows.len() as f32 * 22.0);
    let wid = id("overlay-legend");
    let r = ui.movable(wid, home, &mut off[OV_LEGEND]);
    ui.c.fill(r, HUD_BG);
    ui.c.outline(
        r,
        if ui.grabbed_or_hovered(wid, r) {
            OFF_WHITE
        } else {
            ORANGE.with_alpha(150)
        },
    );
    for (i, (k, l)) in rows.iter().enumerate() {
        let y = r.y + 3.0 + i as f32 * 22.0;
        let cw = ui.c.measure(k, Face::Bold, 10.5).max(10.0) + 12.0;
        keycap(ui, r.x + 9.0 + kw - cw, y + 1.0, k);
        ui.c.text(r.x + 19.0 + kw, y + 3.0, l, Face::Bold, 12.0, ORANGE);
    }
}

/// The air show's hotkey card: shown at the start and while the mouse
/// moves, then faded out.
pub(super) fn draw_hotkey_card(ui: &mut Ui, e: &Engine, off: &mut [(f32, f32); 4]) {
    let (w, h) = ui.c.size();
    let key = |cmd: &str| {
        e.binds
            .keys_for(cmd)
            .iter()
            .map(|k| cvar::key_name(*k))
            .min_by_key(|n| n.len())
    };
    let list: [(&str, &str); 12] = [
        ("nextshow", "Next display"),
        ("incrementvar cam_mode 0 5 1", "Camera"),
        ("pause", "Pause"),
        ("photomode", "Photo mode"),
        ("incrementvar smoke_style 0 3 1", "Smoke style"),
        ("toggle r_drawsmoke", "Smoke on / off"),
        ("stepvar host_timescale -0.25", "Slower"),
        ("stepvar host_timescale 0.25", "Faster"),
        ("incrementvar cl_showfps 0 2 1", "FPS counter"),
        ("incrementvar cl_showperf 0 2 1", "Performance graph"),
        ("incrementvar sim_mode 0 1 1", "Free flight"),
        ("toggle hud_telemetry", "Telemetry"),
    ];
    let mut items: Vec<(String, &str)> = vec![("ESC".into(), "Menu")];
    items.extend(list.iter().filter_map(|(c, l)| key(c).map(|k| (k, *l))));
    let rows = items.len().div_ceil(2);
    let col = 214.0;
    let (bw, bh) = (2.0 * col + 24.0, 40.0 + rows as f32 * 25.0 + 10.0);
    let home = Rect::new(
        ((w - bw) / 2.0).round(),
        (h * 0.62 - bh / 2.0).round().max(60.0),
        bw,
        bh,
    );
    let wid = id("overlay-card");
    let r = ui.movable(wid, home, &mut off[OV_CARD]);
    ui.c.fill(r, HUD_BG);
    ui.c.outline(
        r,
        if ui.grabbed_or_hovered(wid, r) {
            OFF_WHITE
        } else {
            ORANGE
        },
    );
    let bar = Rect::new(r.x, r.y, r.w, 28.0);
    ui.c.fill(bar, ORANGE);
    ui.text_in(bar, 10.0, "制御", Face::Mincho, 16.0, INK);
    ui.c.text(r.x + 50.0, r.y + 3.0, "HOTKEYS", Face::Bold, 18.0, INK);
    ui.c.text(r.x + 136.0, r.y + 7.0, "AIR SHOW", Face::Mono, 12.0, INK);
    ui.stripes(Rect::new(r.right() - 110.0, r.y + 5.0, 98.0, 18.0), INK);
    for (i, (k, l)) in items.iter().enumerate() {
        let x = r.x + 12.0 + (i / rows) as f32 * col;
        let y = r.y + 40.0 + (i % rows) as f32 * 25.0;
        let kw = keycap(ui, x, y, k);
        ui.c.text(x + kw.max(44.0) + 10.0, y + 2.5, l, Face::Bold, 13.0, OFF_WHITE);
    }
}
