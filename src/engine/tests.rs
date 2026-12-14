//! Engine tests: input routing, modes, presentation, config.

use super::*;
use std::cell::Cell;
use std::rc::Rc;

fn engine(w: usize, h: usize) -> (Engine, Rc<Cell<f64>>) {
    let t = Rc::new(Cell::new(0.0));
    let tc = t.clone();
    (Engine::new(w, h, 1, Box::new(move || tc.get())), t)
}

fn step(e: &mut Engine, t: &Cell<f64>, input: &Input) {
    t.set(t.get() + 16.0);
    e.frame(input);
}

fn keys(k: &[u32]) -> Input {
    Input {
        keys: k.to_vec(),
        ..Input::default()
    }
}

#[test]
fn default_presentation_is_the_original_frame() {
    let (mut e, t) = engine(320, 240);
    for _ in 0..60 {
        step(&mut e, &t, &Input::default());
    }
    let r = &e.fb.gfx.r;
    let mut orig = Vec::new();
    crate::present::to_0rgb(&r.fb, r.win_x as usize, 320, 240, &mut orig);
    assert_eq!(e.pixels(), &orig[..]);
}

#[test]
fn binds_and_menu_routing() {
    let (mut e, t) = engine(320, 240);
    step(&mut e, &t, &keys(&[b'F' as u32]));
    assert_eq!(e.get("cl_showfps"), 1.0);
    // While the menu is open, bindings do not fire.
    e.set_menu(true);
    step(&mut e, &t, &keys(&[b'F' as u32]));
    assert_eq!(e.get("cl_showfps"), 1.0);
    step(&mut e, &t, &keys(&[cvar::VK_ESCAPE]));
    assert!(!e.wants_cursor());
    step(&mut e, &t, &keys(&[b'3' as u32]));
    assert_eq!(e.get("smoke_style"), 2.0);
    assert_eq!(e.fb.smoke_type(), ARS_WIRESMOKE);
}

#[test]
fn menu_keyboard_navigation() {
    let (mut e, t) = engine(640, 480);
    e.set_menu(true);
    step(&mut e, &t, &Input::default());
    // Air Show, Free Flight, Options: focus starts on the mode in play
    assert_eq!(e.shell.menu_len, 3);
    step(&mut e, &t, &keys(&[0x28, 0x28, 0x0D]));
    assert!(e.shell.options.is_some());
    step(&mut e, &t, &keys(&[cvar::VK_ESCAPE]));
    assert!(e.shell.options.is_none() && e.shell.menu_open);
    // Up to Free Flight opens the briefing; Escape goes back to the menu
    step(&mut e, &t, &keys(&[0x26, 0x0D]));
    step(&mut e, &t, &Input::default());
    assert!(e.shell.briefing.is_some() && e.shell.menu_open);
    step(&mut e, &t, &keys(&[cvar::VK_ESCAPE]));
    assert!(e.shell.briefing.is_none() && e.shell.menu_open);
    // ... and Enter on the briefing takes off
    step(&mut e, &t, &keys(&[0x0D]));
    step(&mut e, &t, &Input::default());
    assert!(e.shell.briefing.is_some());
    step(&mut e, &t, &keys(&[0x0D]));
    step(&mut e, &t, &Input::default());
    step(&mut e, &t, &Input::default());
    assert!(!e.shell.menu_open && e.shell.briefing.is_none());
    assert_eq!(e.sim_mode(), 1);
}

#[test]
fn free_flight_start_positions() {
    let (mut e, t) = engine(320, 240);
    let at = |e: &mut crate::engine::Engine, start: &str| {
        e.exec(&format!("sim_start {start}; sim_mode flight; respawn"));
        let p = e.game.world.as_ref().unwrap().planes[0].body;
        (p.pos, p.on_ground, e.game.throttle)
    };
    let (pos, ground, thr) = at(&mut e, "runway");
    assert!(ground && thr == 0.0);
    let (pos2, ground, _) = at(&mut e, "approach");
    assert!(!ground && pos2.z < pos.z - 3000.0 && (pos2.x - pos.x).abs() < 1.0);
    let (pos, _, _) = at(&mut e, "mountains");
    assert!(pos.y > crate::sim::terrain::height(pos.x, pos.z) + 500.0);
    let (pos, ground, _) = at(&mut e, "air");
    assert!(!ground && (pos.y - 350.0).abs() < 1.0);
    // N (respawn) uses the chosen start too
    e.exec("sim_start runway; nextshow");
    step(&mut e, &t, &Input::default());
    assert!(e.game.world.as_ref().unwrap().planes[0].body.on_ground);
}

#[test]
fn game_modes_and_held_flight_controls() {
    let (mut e, t) = engine(320, 240);
    e.gpu_available = true;
    e.exec("sim_mode airshow");
    for _ in 0..120 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.game.world.is_some() && e.gpu_scene().is_some());
    assert_eq!(e.get("cam_mode") as usize, 5, "the air show starts on the director");
    assert_eq!(e.game.world.as_ref().unwrap().planes.len(), 4);

    e.exec("sim_mode flight");
    step(&mut e, &t, &Input::default());
    let pitch0 = e.game.flight.pitch;
    // hold the Down arrow (+pitchup) for a second, then let go
    step(&mut e, &t, &keys(&[0x28]));
    for _ in 0..60 {
        step(&mut e, &t, &keys(&[0x28])); // auto-repeat is ignored
    }
    assert!(e.game.actions.pitch_up);
    assert!(
        e.game.flight.pitch > pitch0 + 10.0,
        "pitched up: {}",
        e.game.flight.pitch
    );
    let up = Input {
        keys_up: vec![0x28],
        ..Input::default()
    };
    step(&mut e, &t, &up);
    assert!(!e.game.actions.pitch_up && e.game.held.is_empty());

    e.exec("sim_mode classic");
    step(&mut e, &t, &Input::default());
    assert!(e.game.world.is_none());
}

#[test]
fn photo_mode_pauses_and_restores() {
    let (mut e, t) = engine(320, 240);
    e.exec("sim_mode airshow");
    step(&mut e, &t, &Input::default());
    e.exec("photomode");
    assert!(e.paused() && e.photo_mode());
    assert_eq!(e.get("cam_mode") as usize, 3);
    step(&mut e, &t, &keys(&[cvar::VK_ESCAPE]));
    assert!(!e.paused() && !e.photo_mode());
    assert_eq!(e.get("cam_mode") as usize, 5);
}

#[test]
fn sound_follows_the_aircraft_and_mutes() {
    let (mut e, t) = engine(160, 120);
    e.exec("sim_mode flight; cam_mode chase");
    for _ in 0..20 {
        step(&mut e, &t, &Input::default());
    }
    let v = e.audio.voices[0];
    assert!(
        e.audio.master > 0.0 && v.gain > 0.05 && v.pitch > 0.9 && v.pitch < 1.1,
        "{:?}",
        e.audio
    );
    assert!(e.audio.wind.gain > 0.0, "chase camera moves with the jet");
    e.exec("snd_enable 0");
    step(&mut e, &t, &Input::default());
    assert_eq!(e.audio.master, 0.0);
    // the classic show is heard too
    e.exec("snd_enable 1; sim_mode classic");
    for _ in 0..40 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.audio.master > 0.0);
}

#[test]
fn console_typing_runs_commands() {
    let (mut e, t) = engine(320, 240);
    step(&mut e, &t, &keys(&[cvar::VK_BACKQUOTE]));
    assert!(e.wants_cursor());
    let mut inp = keys(&[b'S' as u32]);
    inp.text = "host_timescale 2.5".into();
    step(&mut e, &t, &inp);
    // Typing "s" in the console must not trigger the S binding or others.
    step(&mut e, &t, &keys(&[0x0D]));
    assert_eq!(e.get("host_timescale"), 2.5);
    assert!(e.log().iter().any(|(l, _)| l == "] host_timescale 2.5"));
}

#[test]
fn pause_freezes_simulation_time() {
    let (mut e, t) = engine(160, 120);
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    e.exec("pause");
    let before = e.fb.telemetry().show_time;
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    assert_eq!(e.fb.telemetry().show_time, before);
    e.exec("pause");
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.fb.telemetry().show_time > before);
}

#[test]
fn config_round_trip() {
    let (mut a, _) = engine(64, 48);
    a.exec("mat_colormode sepia; mat_brightness 1.35; cl_showperf 2; bind Q \"nextshow\"; unbind T");
    let text = a.config_text();
    let (mut b, _) = engine(64, 48);
    b.exec(&text);
    for (x, y) in a.cvars.iter().zip(&b.cvars) {
        assert_eq!(x.value, y.value, "{}", x.name);
    }
    let mut ma = a.binds.map.clone();
    let mut mb = b.binds.map.clone();
    ma.sort();
    mb.sort();
    assert_eq!(ma, mb);
    assert_eq!(b.binds.get(b'Q' as u32), Some("nextshow"));
    assert_eq!(b.binds.get(b'T' as u32), None);
}

#[test]
fn truecolor_keeps_low_bits() {
    let (mut e, t) = engine(320, 240);
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    let low = |e: &Engine| e.fb.gfx.r.fb.iter().any(|p| p & 0x070707 != 0);
    assert!(!low(&e), "the original stores 5:5:5 colours");
    e.exec("enhanced 1");
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    assert!(low(&e));
    assert!(e.fb.hires_clock);
    assert_eq!(e.fb.gfx.r.win_x, 641);
}

#[test]
fn downsample_2x_matches_generic_box_filter() {
    let src: Vec<u32> = (0..64u32 * 32).map(|i| i.wrapping_mul(2654435761)).collect();
    let mut fast = Vec::new();
    post::downsample(&src, 64, 2, 32, 16, &mut fast);
    for y in 0..16 {
        for x in 0..32 {
            let px = [
                src[2 * y * 64 + 2 * x],
                src[2 * y * 64 + 2 * x + 1],
                src[(2 * y + 1) * 64 + 2 * x],
                src[(2 * y + 1) * 64 + 2 * x + 1],
            ];
            let ch = |s: u32| (px.iter().map(|p| (p >> s) & 255).sum::<u32>() + 2) / 4;
            assert_eq!(fast[y * 32 + x], (ch(16) << 16) | (ch(8) << 8) | ch(0));
        }
    }
}

#[test]
fn autofocus_tracks_the_aircraft() {
    let (mut e, t) = engine(320, 240);
    e.gpu_available = true; // the engine only builds the scene
    let range = |e: &Engine| e.telemetry().range;
    for _ in 0..120 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.gpu_scene().is_some());
    let err = (e.focus_distance() - range(&e)).abs() / range(&e);
    assert!(err < 0.05, "focus {} range {}", e.focus_distance(), range(&e));
    assert!(e.gpu_post().dof_focus > 0.0);
    // a new show refocuses at once
    e.exec("nextshow");
    step(&mut e, &t, &Input::default());
    step(&mut e, &t, &Input::default());
    let err = (e.focus_distance() - range(&e)).abs() / range(&e);
    assert!(
        err < 0.05,
        "after nextshow: focus {} range {}",
        e.focus_distance(),
        range(&e)
    );
}

#[test]
fn render_scale_resizes_surface() {
    let (mut e, t) = engine(400, 300);
    e.exec("mat_resolution_scale 50");
    step(&mut e, &t, &Input::default());
    assert_eq!((e.fb.gfx.r.win_x, e.fb.gfx.r.win_y), (201, 151));
    assert_eq!(e.pixels().len(), 400 * 300);
    e.exec("mat_resolution_scale 100; mat_supersample 2x");
    step(&mut e, &t, &Input::default());
    assert_eq!((e.fb.gfx.r.win_x, e.fb.gfx.r.win_y), (801, 601));
    assert_eq!(e.pixels().len(), 400 * 300);
}

#[test]
fn ui_scale_follows_pixel_ratio_and_slider() {
    let (mut e, _t) = engine(1600, 1000);
    assert_eq!(e.ui_scale(), 1.0);
    e.set_pixel_ratio(2.0);
    assert!((e.ui_scale() - 1000.0 / 560.0).abs() < 1e-4); // too small for 2x: fit
    e.resize(3200, 2000);
    assert_eq!(e.ui_scale(), 2.0);
    e.exec("ui_scale 1.5");
    assert_eq!(e.ui_scale(), 3.0);
    e.exec("ui_scale 0"); // the old "automatic" value
    assert_eq!(e.get("ui_scale"), 1.0);
}

#[test]
fn imported_models_replace_aircraft_until_reset() {
    let (mut e, t) = engine(320, 240);
    step(&mut e, &t, &Input::default());
    let glb = crate::engine::model::tests::sample_glb();
    let f16 = 9;
    assert_eq!(crate::assets::AIRCRAFT[f16].0, "F16");
    let built_in = e.fb.models().0[f16].p.len();
    e.load_model("dart.glb", &glb, &|_| None, Some("f16"));
    assert_eq!(e.fb.models().0[f16].p.len(), 6, "imported");
    // kept across a new flight (a new FlyBy)
    e.exec("newflight 5");
    step(&mut e, &t, &Input::default());
    assert_eq!(e.fb.models().0[f16].p.len(), 6, "still imported");
    // and drawn by the world's air show too
    e.exec("sim_mode airshow; sim_aircraft F16");
    for _ in 0..5 {
        step(&mut e, &t, &Input::default());
    }
    e.exec("mdl_reset F16");
    assert_eq!(e.fb.models().0[f16].p.len(), built_in);
    e.exec("newflight 6");
    assert_eq!(e.fb.models().0[f16].p.len(), built_in, "reset sticks");
    // junk is refused without touching the model
    e.load_model("junk.glb", b"junk", &|_| None, Some("F16"));
    assert_eq!(e.fb.models().0[f16].p.len(), built_in);
}

#[test]
fn graphics_presets() {
    let (mut e, _t) = engine(320, 240);
    // Without a GPU the defaults are the original look.
    assert_eq!(e.gfx_preset(), Some(0));
    e.gpu_available = true;
    // With one, the defaults are the improved look.
    assert_eq!(e.gfx_preset(), Some(1));
    e.exec("gfx_preset original");
    assert_eq!(e.gfx_preset(), Some(0));
    assert_eq!(e.get("r_renderer"), 1.0);
    e.exec("gfx_preset toggle");
    assert_eq!(e.gfx_preset(), Some(1));
    assert_eq!(
        (e.get("r_renderer"), e.get("mat_supersample"), e.get("mat_truecolor")),
        (0.0, 1.0, 1.0)
    );
    e.exec("mat_scanlines 1");
    assert_eq!(e.gfx_preset(), None);
    e.exec("gfx_preset toggle");
    assert_eq!(e.gfx_preset(), Some(1), "toggle from a custom mix goes to improved");
}

#[test]
fn graphics_preset_in_the_video_options() {
    let (mut e, t) = engine(1024, 768);
    e.gpu_available = true;
    e.exec("options 0");
    step(&mut e, &t, &Input::default());
    let click = |e: &mut Engine, x: f32, y: f32| {
        for (pressed, released, down) in [(false, false, false), (true, false, true), (false, true, false)] {
            let i = Input {
                pointer: (x, y),
                pressed,
                released,
                down,
                ..Input::default()
            };
            step(e, &t, &i);
        }
    };
    // the dialog is centred: 620x540 at (202, 114); the page starts at
    // y 114+64+18 = 196, the preset buttons at x 202+30+190 = 422..702
    click(&mut e, 480.0, 208.0);
    assert_eq!(e.gfx_preset(), Some(0));
    assert!(e.shell.options.is_some(), "the dialog stays open");
    click(&mut e, 640.0, 208.0);
    assert_eq!(e.gfx_preset(), Some(1));
}

#[test]
fn simulator_jets_keep_original_slots_and_spawn_on_the_runway() {
    let (mut e, t) = engine(320, 180);
    e.exec("sim_mode flight; r_renderer software");
    step(&mut e, &t, &Input::default());
    let original = e.fb.models().0.to_vec();
    assert!(!original.is_empty());
    for jet in ["Swift", "Meridian"] {
        e.exec(&format!("sim_aircraft {jet}; runway"));
        step(&mut e, &t, &Input::default());
        assert_eq!(e.telemetry().aircraft, jet);
        let center = e.fb.models().1.unwrap().pc2[0].pos.p;
        let pos = e.telemetry().position;
        assert!((pos.x - center.x).abs() < 0.01 && (pos.z - center.z).abs() < 1500.);
        assert!(original.iter().zip(e.fb.models().0).all(|(a, b)| Rc::ptr_eq(a, b)));
    }
}

#[test]
fn shared_display_graphics_and_legacy_bindings() {
    let (mut e, t) = engine(640, 360);
    e.gpu_available = true;
    e.exec("sim_mode show; r_drawgrid 1; mat_dof 1; mat_bloom 1");
    step(&mut e, &t, &Input::default());
    let post = e.gpu_post();
    assert!(e.game.world.is_none());
    for (cmd, team) in [
        ("", true),
        ("nextshow", false),
        ("incrementvar sim_mode 0 2 1", true),
        ("incrementvar sim_mode 0 2 1", false),
    ] {
        if cmd.is_empty() {
            t.set(t.get() + 45000.0);
        } else {
            e.exec(cmd);
        }
        step(&mut e, &t, &Input::default());
        assert_eq!(e.game.world.is_some(), team);
        let scene = e.gpu_scene().unwrap();
        assert!(scene.simulator && !scene.grid.is_empty());
        assert_eq!(post.bloom, e.gpu_post().bloom);
        assert_eq!(post.dof_radius, e.gpu_post().dof_radius);
    }
    assert_eq!(e.sim_mode(), 0);
}

#[test]
fn paused_menu_reuses_background_and_keeps_manual_pause() {
    let (mut e, t) = engine(640, 360);
    e.gpu_available = true;
    e.exec("sim_mode flight; hud_hints 0");
    step(&mut e, &t, &Input::default());
    e.set_menu(true);
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    let key = e.gpu_scene().unwrap().frozen.clone().unwrap();
    let now = e.telemetry().show_time;
    let seconds = e.environment.sample.seconds;
    t.set(t.get() + 120000.0);
    step(&mut e, &t, &Input::default());
    assert_eq!(e.overlay_dirty(), Some([0; 4]));
    step(
        &mut e,
        &t,
        &Input {
            pointer: (120.0, 300.0),
            ..Input::default()
        },
    );
    assert!(Rc::ptr_eq(&key, e.gpu_scene().unwrap().frozen.as_ref().unwrap()));
    assert_eq!(e.telemetry().show_time, now);
    assert_eq!(e.environment.sample.seconds, seconds);
    e.exec("env_weather rain");
    step(&mut e, &t, &Input::default());
    assert_eq!(e.gpu_scene().unwrap().weather.rain, 1.0);
    e.exec("pause; resume");
    step(&mut e, &t, &Input::default());
    assert!(e.paused());
    assert!(e.gpu_scene().unwrap().frozen.is_none());
    e.exec("unpause");
    step(&mut e, &t, &Input::default());
    assert!(e.telemetry().show_time > now && e.telemetry().show_time < now + 0.1);
}

#[test]
fn world_clock_wraps_holds_and_weather_moves_independently() {
    let mut env = environment::Environment::default();
    env.update(0.0, 12.0, 1.0, 0);
    let day = env.sample;
    env.update(30000.0, 12.0, 1.0, 0);
    assert_eq!(env.clock(), "00:00");
    assert!(day.day > env.sample.day && day.cover != env.sample.cover);
    env.update(31000.0, 12.0, 0.0, 5);
    assert_eq!(env.clock(), "00:00");
    assert_eq!(env.sample.mist, 1.0);
    env.update(32000.0, 18.0, 0.0, 1);
    assert!(env.sample.dusk > 0.9 && env.sample.cover == 0.0);
}

#[test]
fn a_tap_within_one_frame_does_not_stick() {
    let (mut e, t) = engine(320, 240);
    e.exec("sim_mode flight");
    step(&mut e, &t, &Input::default());
    // key down and up arrive between the same two frames
    let tap = Input {
        keys: vec![0x25],
        keys_up: vec![0x25],
        ..Input::default()
    };
    step(&mut e, &t, &tap);
    assert!(e.game.actions.roll_left, "the tap is felt for a frame");
    step(&mut e, &t, &Input::default());
    assert!(!e.game.actions.roll_left && e.game.held.is_empty(), "and then released");
}

#[test]
fn flight_assist_levels_the_wings() {
    let (mut e, t) = engine(320, 240);
    e.exec("sim_mode flight");
    for _ in 0..10 {
        step(&mut e, &t, &Input::default());
    }
    // a short roll right banks the jet ...
    step(&mut e, &t, &keys(&[0x27]));
    for _ in 0..25 {
        step(&mut e, &t, &Input::default());
    }
    step(
        &mut e,
        &t,
        &Input {
            keys_up: vec![0x27],
            ..Input::default()
        },
    );
    let banked = e.game.flight.bank;
    assert!(banked > 10.0 && banked < 75.0, "banked right {banked}");
    // ... and letting go brings the wings back level
    for _ in 0..240 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.game.flight.bank.abs() < 5.0, "levelled {}", e.game.flight.bank);
    // without the assist the bank stays
    e.exec("sim_assist 0");
    step(&mut e, &t, &keys(&[0x27]));
    for _ in 0..15 {
        step(&mut e, &t, &Input::default());
    }
    step(
        &mut e,
        &t,
        &Input {
            keys_up: vec![0x27],
            ..Input::default()
        },
    );
    for _ in 0..120 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.game.flight.bank.abs() > 10.0, "held {}", e.game.flight.bank);
}

#[test]
fn the_air_show_plays_on_behind_the_menu() {
    let (mut e, t) = engine(640, 360);
    e.gpu_available = true;
    e.exec("sim_mode show; cl_showfps 0; cl_showperf 0");
    e.set_menu(true);
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    let before = e.telemetry().show_time;
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.telemetry().show_time > before, "the show runs under the menu");
    assert!(e.gpu_scene().unwrap().frozen.is_none());
    // an unchanged menu is not repainted
    assert_eq!(e.overlay_dirty(), Some([0; 4]));
    // free flight still holds still behind it
    e.exec("sim_mode flight");
    step(&mut e, &t, &Input::default());
    step(&mut e, &t, &Input::default());
    let held = e.telemetry().show_time;
    for _ in 0..10 {
        step(&mut e, &t, &Input::default());
    }
    assert_eq!(e.telemetry().show_time, held);
}

#[test]
fn hotkey_card_and_draggable_overlays() {
    let (mut e, t) = engine(1024, 768);
    e.gpu_available = true;
    e.exec("sim_mode show; cl_showperf 1; cl_showfps 0");
    step(&mut e, &t, &Input::default());
    // the card comes up at the start of the show (without the cursor)
    for _ in 0..20 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.shell.card_until > t.get() && !e.wants_cursor());
    // and goes after a few seconds
    for _ in 0..250 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.shell.card_until < t.get());
    // moving the mouse brings it back, with the cursor
    let at = |x: f32, y: f32, down: bool, pressed: bool, released: bool| Input {
        pointer: (x, y),
        down,
        pressed,
        released,
        ..Input::default()
    };
    step(&mut e, &t, &at(500.0, 500.0, false, false, false));
    assert!(e.wants_cursor() && e.shell.card_until > t.get());
    // drag the performance panel by 200 px left and 300 px down
    let (x, y) = (1024.0 - 100.0, 40.0);
    step(&mut e, &t, &at(x, y, true, true, false));
    step(&mut e, &t, &at(x - 200.0, y + 300.0, true, false, false));
    step(&mut e, &t, &at(x - 200.0, y + 300.0, false, false, true));
    assert_eq!(e.shell.overlay_off[super::shell::OV_PERF_INDEX], (-200.0, 300.0));
}

#[test]
fn detailed_models_only_on_the_gpu() {
    let (mut e, t) = engine(640, 360);
    e.exec("sim_mode show");
    step(&mut e, &t, &Input::default());
    // (a detailed model is imported once its aircraft flies)
    let cur = e.fb.current_aircraft();
    let faces = |e: &Engine| e.fb.models().0[cur].p.len();
    let original = faces(&e);
    assert_eq!(faces(&e), original, "the software renderer keeps the original");
    e.gpu_available = true;
    e.exec("r_renderer gpu");
    step(&mut e, &t, &Input::default());
    assert!(faces(&e) > 10 * original, "the detailed model with the GPU");
    e.exec("r_detailmodels 0");
    step(&mut e, &t, &Input::default());
    assert_eq!(faces(&e), original);
    e.exec("r_detailmodels 1");
    step(&mut e, &t, &Input::default());
    assert!(faces(&e) > 10 * original);
    e.exec("r_renderer software");
    step(&mut e, &t, &Input::default());
    assert_eq!(faces(&e), original, "the software renderer is the original's");
}

#[test]
fn old_config_gains_new_default_binds() {
    // A config saved before the flight controls existed: its full bind
    // list (after `unbindall`) has none of them and no `bindversion`.
    let (mut e, _) = engine(64, 48);
    let old =
        "unbindall\nbind \"N\" \"nextshow\"\nbind \"R\" \"incrementvar mat_renderer 0 2 1\"\nbind \"Q\" \"pause\"\n";
    assert!(e.load_config(old));
    assert_eq!(e.binds.get(0x26), Some("+pitchdown")); // UPARROW
    assert_eq!(e.binds.get(b'W' as u32), Some("+pitchdown"));
    assert_eq!(e.binds.get(b'N' as u32), Some("nextshow"));
    // A user's own binding wins over a default key...
    assert_eq!(e.binds.get(b'Q' as u32), Some("pause"));
    // ...and retired commands give their key back.
    assert_eq!(e.binds.get(b'R' as u32), Some("incrementvar r_renderer 0 1 1"));

    // A current config keeps a deliberate unbind.
    e.exec("unbind W");
    let text = e.config_text();
    let (mut f, _) = engine(64, 48);
    assert!(!f.load_config(&text));
    assert_eq!(f.binds.get(b'W' as u32), None);
}

#[test]
fn crash_then_fly_again() {
    let (mut e, t) = engine(320, 240);
    e.exec("sim_mode flight; sim_goto 0 40 0; +pitchdown; throttle 1");
    let mut crashed = false;
    for _ in 0..600 {
        step(&mut e, &t, &Input::default());
        if e.game.flight.crash.is_some() {
            crashed = true;
            break;
        }
    }
    assert!(crashed, "dived into the ground");
    // no PULL UP alarm over a wreck, but a boom
    assert_eq!(e.game.flight.alarm(), crate::audio::Alarm::None);
    e.exec("-pitchdown; nextshow");
    for _ in 0..3 {
        step(&mut e, &t, &Input::default());
    }
    assert!(e.game.flight.crash.is_none());
    assert!(e.game.world.as_ref().unwrap().planes[0].wreck.is_none());
}

#[test]
fn briefing_start_buttons_clear_of_the_frame_rate_overlays() {
    // The performance panel used to sit over the start buttons and take
    // their clicks.
    let (mut e, t) = engine(800, 600);
    e.exec("cl_showfps 2; cl_showperf 2; briefing");
    for _ in 0..30 {
        step(&mut e, &t, &Input::default());
    }
    step(&mut e, &t, &keys(&[0x09])); // TAB: the flight page
    let click = |e: &mut Engine, x: f32, y: f32| {
        for (pressed, released, down) in [(false, false, false), (true, false, true), (false, true, false)] {
            let i = Input {
                pointer: (x, y),
                pressed,
                released,
                down,
                ..Input::default()
            };
            step(e, &t, &i);
        }
    };
    // panel x 390, content 406..750, below the overlays (perf panel
    // 50..236, so the panel starts at 250): AIRBORNE / APPROACH /
    // MOUNTAINS at y 286, RUNWAY / ENGINE OFF (172 wide) at 317
    click(&mut e, 660.0, 331.0); // RUNWAY, ENGINE OFF
    click(&mut e, 480.0, 331.0); // RUNWAY
    click(&mut e, 600.0, 300.0); // MOUNTAINS
    click(&mut e, 480.0, 331.0); // RUNWAY
    step(&mut e, &t, &keys(&[0x0D])); // ENTER: fly
    assert!(e.shell.briefing.is_none());
    assert_eq!(e.get("sim_start"), 1.0, "runway picked");
}

#[test]
fn cold_start_on_the_runway() {
    use crate::sim::fdm::{EngineState, START_SECONDS};
    let (mut e, t) = engine(320, 240);
    e.exec("sim_start cold; sim_mode flight; respawn");
    step(&mut e, &t, &Input::default());
    let plane = |e: &Engine| e.game.world.as_ref().unwrap().planes[0].body;
    assert_eq!(plane(&e).engine, EngineState::Off);
    assert!(plane(&e).on_ground);
    // the throttle does nothing with the engine off
    e.exec("+throttleup");
    for _ in 0..120 {
        step(&mut e, &t, &Input::default());
    }
    e.exec("-throttleup");
    assert_eq!(plane(&e).spool, 0.0);
    assert!(plane(&e).vel.len() < 0.5, "still parked");

    e.exec("engine");
    step(&mut e, &t, &Input::default());
    assert!(matches!(plane(&e).engine, EngineState::Starting(_)));
    assert!(matches!(e.game.flight.engine, EngineState::Starting(_)));
    let frames = (START_SECONDS * 1000.0 / 16.0) as usize + 30;
    for _ in 0..frames {
        step(&mut e, &t, &Input::default());
    }
    assert_eq!(plane(&e).engine, EngineState::Running);
    // now it pulls
    e.exec("+throttleup");
    for _ in 0..300 {
        step(&mut e, &t, &Input::default());
    }
    assert!(plane(&e).spool > 0.5 && plane(&e).vel.len() > 5.0, "{:?}", plane(&e));
    // shut it down again
    e.exec("engine stop");
    assert_eq!(plane(&e).engine, EngineState::Off);
    // fly again starts cold again
    e.exec("-throttleup; nextshow");
    step(&mut e, &t, &Input::default());
    assert_eq!(plane(&e).engine, EngineState::Off);
}
