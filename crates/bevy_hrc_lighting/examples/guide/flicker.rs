//! How a small lamp's light wavers as it's carried across the grid's cells, with
//! [`steady`](bevy_hrc_lighting::Shape::steady) and without: a film of each, and
//! a chart.

use std::io::Write;
use std::process::{Command, Stdio};

use bevy::prelude::*;
use image::imageops::{FilterType, resize};

use crate::features::run;
use crate::features::steady::{Carried, LAP, carried_to, with, without};
use crate::harness::Studio;

/// The films' size, and their frames a second.
const FILM: UVec2 = UVec2::new(960, 540);
const RATE: u32 = 30;

/// Films a lamp as it's carried round once, steady and not, so that they can
/// play over and over. `ffmpeg` has to be on the path.
pub fn save_movies(folder: &str) {
    let mut studio = Studio::open(default()).expect("a GPU");
    for (how, sample) in [
        ("with", (|world| run(world, with)) as fn(&mut World)),
        ("without", |world| run(world, without)),
    ] {
        let path = format!("{folder}/steady-{how}.mp4");
        let (size, rate) = (format!("{}x{}", FILM.x, FILM.y), RATE.to_string());
        let mut ffmpeg = Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
            .args(["-s", &size, "-r", &rate, "-i", "-"])
            // What every browser can play, and can start before it has it all.
            .args(["-c:v", "libx264", "-crf", "20", "-preset", "slow"])
            .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart", &path])
            .stdin(Stdio::piped())
            .spawn()
            .expect("ffmpeg");
        let mut frames = ffmpeg.stdin.take().expect("a pipe to ffmpeg");
        studio.show(sample);
        for frame in 0..(LAP * RATE as f32) as u32 {
            move_lamp(&mut studio, carried_to(frame as f32 / RATE as f32));
            let picture = resize(&studio.picture(), FILM.x, FILM.y, FilterType::Triangle);
            frames.write_all(&picture).expect("ffmpeg takes a frame");
        }
        drop(frames);
        assert!(ffmpeg.wait().expect("ffmpeg").success(), "{path}");
        println!("{path}");
    }
}

/// Puts the lamp at `to`, and lights the room by it.
fn move_lamp(studio: &mut Studio, to: Vec2) {
    let world = studio.app.world_mut();
    let mut lamps = world.query_filtered::<&mut Transform, With<Carried>>();
    for mut lamp in lamps.iter_mut(world) {
        lamp.translation = to.extend(lamp.translation.z);
    }
    studio.run(2);
}

/// How far the lamp goes: 8 cells, at 4 units a cell.
const FAR: f32 = 32.0;
const STEPS: usize = 128;
/// Where its light is measured, and how big a patch.
const SPOT: Vec2 = Vec2::new(-120.0, -330.0);
const PATCH: i32 = 24;

/// Measures both, and draws them as a chart.
pub fn save_chart(path: &str) {
    let mut studio = Studio::open(default()).expect("a GPU");
    let steady = brightness(&mut studio, |world| run(world, with));
    let plain = brightness(&mut studio, |world| run(world, without));
    for (name, line) in [("steady", &steady), ("plain", &plain)] {
        let most = line.iter().fold(0.0, |most: f32, v| most.max(v.abs()));
        println!("{name}: up to {most:.2}% from its usual brightness");
    }
    std::fs::write(path, chart(&plain, &steady)).expect("a chart to save");
}

/// How far the light at [`SPOT`] is from a smooth curve at each step, in percent.
fn brightness(studio: &mut Studio, sample: fn(&mut World)) -> Vec<f32> {
    studio.show(sample);
    let values: Vec<f32> = (0..=STEPS)
        .map(|step| {
            let along = FAR * (step as f32 / STEPS as f32 - 0.5);
            move_lamp(studio, Vec2::new(along, 0.0));
            let picture = studio.picture();
            let middle = IVec2::new(960 + SPOT.x as i32, 540 - SPOT.y as i32);
            let mut sum = 0.0;
            for y in -PATCH..PATCH {
                for x in -PATCH..PATCH {
                    let at = (middle + IVec2::new(x, y)).as_uvec2();
                    let [r, g, b] = picture.get_pixel(at.x, at.y).0;
                    sum += Color::srgb_u8(r, g, b).to_linear().green;
                }
            }
            sum
        })
        .collect();
    // The lamp does come nearer and go further: that's a straight line, over so
    // short a way.
    let n = values.len() as f32;
    let mean = values.iter().sum::<f32>() / n;
    let middle = (n - 1.0) / 2.0;
    let (mut up, mut along) = (0.0, 0.0);
    for (i, v) in values.iter().enumerate() {
        let x = i as f32 - middle;
        up += x * (v - mean);
        along += x * x;
    }
    let slope = up / along;
    let fit = |i: usize| mean + slope * (i as f32 - middle);
    values
        .iter()
        .enumerate()
        .map(|(i, v)| 100.0 * (v / fit(i) - 1.0))
        .collect()
}

/// The chart, as an SVG that takes its colours from the page that it's in.
fn chart(plain: &[f32], steady: &[f32]) -> String {
    let (left, top, wide, high) = (56.0, 20.0, 560.0, 220.0);
    let most = plain
        .iter()
        .chain(steady)
        .fold(1.0_f32, |m, v| m.max(v.abs()))
        .ceil();
    let y = |v: f32| top + high * (0.5 - 0.5 * v / most);
    let line = |values: &[f32]| {
        let last = (values.len() - 1) as f32;
        let at =
            |(i, v): (usize, &f32)| format!("{:.1},{:.1}", left + wide * i as f32 / last, y(*v));
        values
            .iter()
            .enumerate()
            .map(at)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut svg = String::from(
        "<svg class=\"diagram\" viewBox=\"0 0 720 290\" role=\"img\" \
         aria-label=\"The light's brightness as a lamp moves 8 cells, with steady and without\">\n",
    );
    for v in [-most, 0.0, most] {
        svg += &format!(
            "<line class=\"rule\" x1=\"{left}\" x2=\"{}\" y1=\"{1:.1}\" y2=\"{1:.1}\"/>\
             <text x=\"{2}\" y=\"{3:.1}\" text-anchor=\"end\">{4}</text>\n",
            left + wide,
            y(v),
            left - 8.0,
            y(v) + 4.0,
            if v == 0.0 {
                "0%".into()
            } else {
                format!("{v:+}%")
            },
        );
    }
    for cell in 0..=8 {
        let x = left + wide * cell as f32 / 8.0;
        svg += &format!(
            "<text x=\"{x}\" y=\"{}\" text-anchor=\"middle\">{cell}</text>\n",
            top + high + 18.0
        );
    }
    svg += &format!(
        "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\">How far the lamp has moved, in cells</text>\n",
        left + wide / 2.0,
        top + high + 40.0
    );
    // Each named where it ends, apart enough to read.
    let end = |values: &[f32]| y(*values.last().unwrap_or(&0.0));
    let middle = f32::midpoint(end(plain), end(steady));
    let apart = (end(plain) - end(steady)).abs().max(18.0) / 2.0;
    let down = (end(plain) - end(steady)).signum() * apart;
    for (name, class, values, at) in [
        ("not steady", "warm", plain, middle + down),
        ("steady", "cool", steady, middle - down),
    ] {
        svg += &format!(
            "<polyline class=\"{class}\" points=\"{}\"/>\n",
            line(values)
        );
        let (x, y) = (left + wide + 8.0, at + 4.0);
        svg += &format!("<text x=\"{x}\" y=\"{y:.1}\">{name}</text>\n");
    }
    svg + "</svg>\n"
}
