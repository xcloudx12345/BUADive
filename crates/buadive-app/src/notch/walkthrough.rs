//! Reproducible overlay recording. No desktop capture, input injection or provider calls.
//! BUADIVE_SNAP_SIZE=1160x770 cargo test -p buadive-app --bin buadive record_walkthrough -- --ignored
use super::*;
use crate::companion::{render_headless_snap, ActiveTab};
use buadive_cursor::{
    annotate::{annotation_frame, Ink},
    overlay::PointerMotion,
    AnnotationItem,
};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const W: u32 = 1440;
const H: u32 = 900;
const X: i32 = 140;
const Y: i32 = 84;
const FPS: u32 = 60;

fn layer(frame: &mut Pixmap, x: i32, y: i32, src: &Pixmap, opacity: f32) {
    frame.draw_pixmap(
        x,
        y,
        src.as_ref(),
        &PixmapPaint {
            opacity,
            ..Default::default()
        },
        Transform::identity(),
        None,
    );
}

// Simulated wallpaper separates the black display edge from the black Rune window.
fn wallpaper() -> Pixmap {
    let mut pm = Pixmap::new(W, H).unwrap();
    for (i, pixel) in pm.data_mut().chunks_exact_mut(4).enumerate() {
        let x = (i as u32 % W) as f32 / W as f32;
        let y = (i as u32 / W) as f32 / H as f32;
        let wave = 0.42 + 0.27 * (5.2 * x + 1.1).cos();
        let silk = 1. / (1. + 8. * (y - wave).abs());
        let light = (1. - y) * 0.56 + silk * 0.44;
        pixel.copy_from_slice(&[
            (41. + 126. * light + 36. * x) as u8,
            (55. + 158. * light) as u8,
            (106. + 149. * light) as u8,
            255,
        ]);
    }
    let mut paint = Paint::default();
    for spread in (1..=22).rev() {
        let r = spread as f32 * 1.85;
        let path = rounded_rect(
            X as f32 - r,
            Y as f32 - r + 9.,
            1160. + r * 2.,
            770. + r * 2.,
            12. + r,
        )
        .unwrap();
        paint.set_color_rgba8(4, 7, 31, (24 - spread) as u8);
        pm.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    pm
}

fn screen(dir: &Path, background: &Pixmap, tab: ActiveTab, name: &str) -> Result<Pixmap> {
    let file = dir.join(format!("rune-{name}.png"));
    render_headless_snap(file.to_str().unwrap(), tab, name)?;
    let image = Pixmap::load_png(file)?;
    assert_eq!(
        (image.width(), image.height()),
        (1160, 770),
        "Set BUADIVE_SNAP_SIZE=1160x770"
    );
    let mut pm = background.clone();
    let mut clip = tiny_skia::Mask::new(W, H).unwrap();
    let outline = rounded_rect(X as f32, Y as f32, 1160., 770., 10.).unwrap();
    clip.fill_path(&outline, FillRule::Winding, true, Transform::identity());
    pm.draw_pixmap(X, Y, image.as_ref(), &PixmapPaint::default(), Transform::identity(), Some(&clip));
    Ok(pm)
}

fn caption(frame: u32, motion: &mut NotchMotion) -> Pixmap {
    use Activity::*;
    let (activity, text) = match frame {
        0..=89 => (Thinking, "Find the cursor controls"),
        90..=134 => (Acting, "Clicking Settings"),
        135..=174 => (Acting, "Clicking Controls"),
        175..=230 => (Reading, "Capturing screen"),
        231..=286 => (Thinking, "Show both display options"),
        287..=362 => (Acting, "Highlighting Compact"),
        363..=424 => (Acting, "Drawing an arrow"),
        425..=500 => (Acting, "Circling the cursor switch"),
        501..=566 => (Acting, "Drawing on screen"),
        567..=639 => (Verifying, ""),
        _ => (Idle, ""),
    };
    motion.advance((24..704).contains(&frame), true, 0., 1. / FPS as f32, false);
    let rows = NotchRows {
        lang: UiLanguage::English,
        activity,
        running: activity != Idle,
        compact: true,
        seconds: frame as f32 / FPS as f32,
        tools: text,
        thinking: text,
        output: if activity == Idle {
            "Both controls marked"
        } else {
            ""
        },
        flash: None,
        clock: "",
        speech: "",
        partial: "",
        tool_history: &[],
        reply_lines: &[],
        output_page: 0,
        reading_aloud: false,
        monitoring: false,
        show_compact_output: false,
        network_badge: None,
        cli_startup: None,
        speaking: false,
        listening: false,
        typing_active: false,
        draft: "",
    };
    paint_notch(
        *motion,
        1.5,
        &[0.; 16],
        &rows,
        None,
        None,
        false,
        false,
        false,
        inter(false),
        inter(true),
    )
    .unwrap()
}

fn mark(frame: u32) -> Option<AnnotationItem> {
    Some(match frame {
        287 => AnnotationItem::Box {
            x: X + 951,
            y: Y + 197,
            width: 91,
            height: 44,
            color: None,
            label: None,
            fill_alpha: Some(26),
        },
        363 => AnnotationItem::Arrow {
            from_x: X + 787,
            from_y: Y + 316,
            to_x: X + 937,
            to_y: Y + 228,
            color: None,
            label: Some("Compact mode".into()),
        },
        425 => AnnotationItem::Circle {
            cx: X + 1091,
            cy: Y + 664,
            rx: 33,
            ry: Some(23),
            color: Some("#52D8BB".into()),
            label: Some("Agent cursor".into()),
        },
        501 => AnnotationItem::Line {
            points: (0..=64)
                .map(|i| {
                    let t = i as f32 / 64.;
                    (
                        X + 290 + i * 2,
                        Y + 664 + (2. * (t * 6.).sin() - t * 3.) as i32,
                    )
                })
                .collect(),
            color: Some("#52D8BB".into()),
            width: Some(3.),
        },
        _ => return None,
    })
}

#[test]
#[ignore = "Writes a 60 fps preview using a local ffmpeg installation"]
fn record_walkthrough() -> Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/showcase");
    std::fs::create_dir_all(&dir)?;
    let bg = wallpaper();
    let home = screen(&dir, &bg, ActiveTab::Timeline, "home")?;
    let settings = screen(&dir, &bg, ActiveTab::Models, "models")?;
    let controls = screen(&dir, &bg, ActiveTab::Models, "controls")?;
    let mut encoder = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            "1440x900",
            "-framerate",
            "60",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-threads",
            "4",
            "-preset",
            "veryfast",
            "-crf",
            "14",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(dir.join("BUA-motion.mp4"))
        .stdin(Stdio::piped())
        .spawn()?;
    let mut stream = encoder.stdin.take().unwrap();
    let start = Instant::now();
    let mut pointer = PointerMotion::default();
    let mut motion = NotchMotion::new(false);
    let mut marks = Vec::new();
    let mut ink = None;
    let mut overlay = None;
    for i in 0..756 {
        let now = start + Duration::from_secs_f64(i as f64 / FPS as f64);
        let mut frame = match i {
            0..=93 => &home,
            94..=151 => &settings,
            _ => &controls,
        }
        .clone();
        match i {
            90 => pointer.target(now, X + 92, Y + 178, 210, true),
            135 => pointer.target(now, X + 438, Y + 109, 265, true),
            175 => pointer.hide(),
            _ => {}
        }
        if let Some(item) = mark(i) {
            let path = Ink::new(&item, now, 280).unwrap();
            pointer.trace(vec![path.clone()]);
            marks.push(item);
            ink = Some(path);
        }
        if ink.is_some() {
            overlay = annotation_frame(&marks, ink.as_slice(), now);
            if ink.as_ref().is_some_and(|s| now >= s.end()) {
                ink = None;
            }
        }
        if let Some((x, y, pm)) = &overlay {
            let opacity = ((690. - i as f32) / 10.).clamp(0., 1.);
            if opacity > 0. {
                layer(&mut frame, *x, *y, pm, opacity);
            }
        }
        if let Some((x, y, pm, alpha)) = pointer.frame(now) {
            if i == 320 {
                // Keep an uncomposited frame for checking the edge on light and dark screens.
                pm.save_png(dir.join("pointer.png"))?;
            }
            layer(&mut frame, x, y, &pm, alpha);
        }
        let notch = caption(i, &mut motion);
        layer(&mut frame, ((W - notch.width()) / 2) as i32, 0, &notch, 1.);
        let still = match i {
            11 => Some("idle"),
            440 => Some("glide"),
            65 => Some("plan"),
            155 => Some("click"),
            205 => Some("capture"),
            405 => Some("arrow"),
            482 => Some("circle"),
            532 => Some("drawing"),
            600 => Some("complete"),
            _ => None,
        };
        if let Some(name) = still {
            frame.save_png(dir.join(format!("{name}.png")))?;
        }
        stream.write_all(frame.data())?;
    }
    drop(stream);
    anyhow::ensure!(encoder.wait()?.success(), "ffmpeg encoding failed");
    Ok(())
}
