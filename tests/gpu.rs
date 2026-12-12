//! GPU renderer image tests: headless captures of fixed scenes compared
//! with reference images (`tests/gpu_ref/*.ppm`) within a tolerance, since
//! GPUs and drivers rasterise and filter slightly differently.  Machines
//! without a GPU adapter skip these tests.
//!
//! `FLYBY_BLESS=1 cargo test --release --test gpu` rewrites the references
//! (after a deliberate rendering change; look at them first).

#![cfg(not(target_arch = "wasm32"))]

use flyby2::engine::Engine;
use flyby2::gpu::Gpu;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

const W: u32 = 320;
const H: u32 = 180;

/// One GPU device at a time: drivers (WARP on Windows CI in particular) do
/// not all cope with several created and used from parallel test threads.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn gpu() -> Option<(Gpu, std::sync::MutexGuard<'static, ()>)> {
    let lock = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    match pollster::block_on(Gpu::new_headless(W, H)) {
        Ok(g) => Some((g, lock)),
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    }
}

/// Run the engine headless for `frames` 1/60 s frames after `cmds` and
/// capture the GPU's presented frame (0x00RRGGBB).
fn shot(g: &mut Gpu, cmds: &str, frames: usize) -> Vec<u32> {
    let t = Rc::new(Cell::new(0.0f64));
    let clock = t.clone();
    let mut e = Engine::new(W as usize, H as usize, 1, Box::new(move || clock.get()));
    e.gpu_available = true;
    e.set_menu(false);
    e.exec("hud_hints 0; r_renderer gpu");
    e.exec(cmds);
    for _ in 0..frames {
        t.set(t.get() + 1000.0 / 60.0);
        e.frame(&Default::default());
    }
    let (w, h) = e.size();
    let scene = e.gpu_scene().expect("the engine prepared a GPU scene");
    g.capture_scene(scene, e.pixels(), w as u32, h as u32, &e.gpu_post())
        .expect("capture")
}

fn ref_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/gpu_ref/{name}.ppm"))
}

fn write_ppm(path: &PathBuf, px: &[u32]) {
    let mut data = format!("P6\n{W} {H}\n255\n").into_bytes();
    for &p in px {
        data.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
}

fn read_ppm(path: &PathBuf) -> Vec<u32> {
    let data = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e} (bless with FLYBY_BLESS=1)", path.display()));
    let header = format!("P6\n{W} {H}\n255\n");
    assert!(
        data.starts_with(header.as_bytes()),
        "{}: unexpected header",
        path.display()
    );
    data[header.len()..]
        .chunks(3)
        .map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)
        .collect()
}

/// Compare with the reference: small average error, and only a sliver of
/// pixels (edges, which drivers antialias differently) far off.
fn check(name: &str, px: &[u32]) {
    let path = ref_path(name);
    if std::env::var_os("FLYBY_BLESS").is_some() {
        write_ppm(&path, px);
        return;
    }
    let want = read_ppm(&path);
    assert_eq!(want.len(), px.len());
    let ch = |p: u32, s: u32| ((p >> s) & 0xff) as i32;
    let (mut sum, mut far) = (0u64, 0usize);
    for (&a, &b) in px.iter().zip(&want) {
        let d = [16, 8, 0].iter().map(|&s| (ch(a, s) - ch(b, s)).abs()).max().unwrap();
        sum += d as u64;
        if d > 48 {
            far += 1;
        }
    }
    let mean = sum as f64 / px.len() as f64;
    let far_frac = far as f64 / px.len() as f64;
    // Mean error absorbs dither and noise differences between adapters (WARP on
    // Windows lands near 3); the far-off fraction catches real regressions.
    if mean > 6.0 || far_frac > 0.02 {
        let got = std::env::temp_dir().join(format!("flyby-gpu-{name}.ppm"));
        write_ppm(&got, px);
        panic!(
            "{name}: mean error {mean:.2}, {:.2}% pixels far off (got {})",
            far_frac * 100.0,
            got.display()
        );
    }
}

/// Basic sanity independent of the reference: sky above, ground below,
/// and not a flat image.
fn sane(px: &[u32]) {
    let ch = |p: u32, s: u32| (p >> s) & 0xff;
    let top = px[(W / 2) as usize];
    assert!(ch(top, 0) > ch(top, 16), "sky is bluish: {top:06x}");
    let distinct: std::collections::HashSet<u32> = px.iter().copied().collect();
    assert!(distinct.len() > 200, "image has detail ({} colours)", distinct.len());
}

#[test]
fn classic_show_matches_reference() {
    let Some((mut g, _lock)) = gpu() else { return };
    let px = shot(&mut g, "", 150);
    sane(&px);
    check("classic", &px);
}

#[test]
fn air_show_chase_matches_reference() {
    let Some((mut g, _lock)) = gpu() else { return };
    let px = shot(&mut g, "sim_mode airshow; cam_mode chase", 120);
    sane(&px);
    check("airshow_chase", &px);
}

#[test]
fn enhanced_flight_matches_reference() {
    let Some((mut g, _lock)) = gpu() else { return };
    let px = shot(&mut g, "enhanced 1; sim_mode flight; cam_mode tower", 90);
    sane(&px);
    check("enhanced_flight", &px);
}

#[test]
fn capture_is_deterministic() {
    let Some((mut g, _lock)) = gpu() else { return };
    let a = shot(&mut g, "sim_mode flight; cam_mode chase", 60);
    let b = shot(&mut g, "sim_mode flight; cam_mode chase", 60);
    assert!(a == b, "two identical runs render the same pixels");
}

#[test]
fn shader_reload_keeps_working_pipelines_on_error() {
    let Some((mut g, _lock)) = gpu() else { return };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/gpu/shaders");
    g.reload_shaders(&dir).expect("the shipped shaders compile");
    // a broken copy is rejected and the previous pipelines stay
    let bad = std::env::temp_dir().join(format!("flyby-bad-shaders-{}", std::process::id()));
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("scene.wgsl"), "fn broken( {").unwrap();
    std::fs::copy(dir.join("post.wgsl"), bad.join("post.wgsl")).unwrap();
    assert!(g.reload_shaders(&bad).is_err());
    let _ = std::fs::remove_dir_all(&bad);
    sane(&shot(&mut g, "", 30));
}

/// Resident memory of this process in KB (`ps`; None where unavailable).
fn rss_kb() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Presenting while the surface cannot be acquired (a hidden window; a
/// headless device has no surface at all) must not stage uploads that are
/// never submitted: that leaked a frame per loop, gigabytes a second.
#[test]
fn presenting_without_a_surface_does_not_leak() {
    let Some((mut g, _lock)) = gpu() else { return };
    let (w, h) = (1280u32, 720u32);
    let px = vec![0x00336699u32; (w * h) as usize];
    g.present_software(&px, w, h);
    let Some(before) = rss_kb() else { return };
    for _ in 0..150 {
        g.present_software(&px, w, h);
    }
    let grown = rss_kb().unwrap_or(before).saturating_sub(before);
    // 150 leaked frames would be ~550 MB
    assert!(grown < 150_000, "grew {grown} KB");
}

#[test]
fn cloud_volume_is_visible_inside_and_from_above() {
    let Some((mut g, _lock)) = gpu() else { return };
    let t = Rc::new(Cell::new(0.0));
    let clock = t.clone();
    let mut e = Engine::new(W as usize, H as usize, 1, Box::new(move || clock.get()));
    e.gpu_available = true;
    e.set_menu(false);
    e.exec("r_renderer gpu; sim_mode flight; sim_aircraft Meridian; cam_mode orbit; mat_motionblur 0; mat_dof 0");
    e.frame(&Default::default());
    for height in [2800., 4100.] {
        let plane = &mut e.game.world.as_mut().unwrap().planes[0];
        plane.body.pos.y = height;
        plane.prev.pos.y = height;
        t.set(t.get() + 16.);
        e.frame(&Default::default());
        let scene = e.gpu_scene().unwrap();
        assert!((scene.eye[1] - height as f32).abs() < 100.);
        let mut render = |clouds| {
            let mut post = e.gpu_post();
            post.clouds = clouds;
            g.capture_scene(scene, e.pixels(), W, H, &post).unwrap()
        };
        let clear = render(0.);
        let cloudy = render(1.);
        // With the eye above the cloud tops, looking down through the layer
        // should brighten the ground. Cloud shadows alone would darken it.
        let lower = clear.len() * 2 / 3;
        let brighter = clear[lower..]
            .iter()
            .zip(&cloudy[lower..])
            .filter(|(a, b)| (*b & 255) > (*a & 255) + 25)
            .count();
        assert!(brighter > 500, "{height} m: only {brighter} lower pixels brightened");
    }
}

#[test]
fn paused_background_survives_recomposition_and_reacts_to_world_settings() {
    let Some((mut g, _lock)) = gpu() else { return };
    let mut e = Engine::new(W as usize, H as usize, 1, Box::new(|| 0.0));
    e.gpu_available = true;
    e.exec("sim_mode flight; gamemenu; env_weather clear; env_time 12; env_day_minutes 0");
    let mut capture = |engine: &mut Engine| {
        engine.frame(&Default::default());
        let scene = engine.gpu_scene().unwrap();
        assert!(scene.frozen.is_some());
        g.capture_scene(scene, engine.pixels(), W, H, &engine.gpu_post())
            .unwrap()
    };
    let day = capture(&mut e);
    assert!(day == capture(&mut e), "cached composite changed");
    e.exec("env_time 0");
    let night = capture(&mut e);
    let brightness = |image: &[u32]| image.iter().map(|p| p & 255).sum::<u32>();
    assert!(brightness(&night) < brightness(&day) / 2);
    e.exec("env_weather rain; env_time 12");
    let rain = capture(&mut e);
    assert!(
        day.iter()
            .zip(&rain)
            .filter(|(a, b)| (*a & 255u32).abs_diff(*b & 255u32) > 15)
            .count()
            > day.len() / 8
    );
}
