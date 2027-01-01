//! The guide in `book/`. Its samples are the `guide` example's: each must run,
//! bring no warnings, and change what shows as the guide says. Its pages must
//! quote code that's there, and no other.
#![cfg(feature = "sprites")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::{Event, Level, Subscriber};
use bevy::log::tracing_subscriber::Layer;
use bevy::log::tracing_subscriber::layer::Context;
use bevy::log::{BoxedLayer, LogPlugin};
use bevy::prelude::*;
use image::RgbImage;

#[path = "../examples/guide/common.rs"]
mod common;
#[path = "../examples/guide/features/mod.rs"]
mod features;
#[path = "../examples/guide/harness.rs"]
mod harness;
#[allow(dead_code, reason = "the samples only want its noise")]
#[path = "../examples/guide/maps.rs"]
mod maps;
#[allow(dead_code, reason = "the guide shows more than is tried")]
#[path = "../examples/guide/usage.rs"]
mod usage;

use features::FEATURES;
use harness::Studio;

/// What the app has warned of.
static WARNINGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Listener;

impl<S: Subscriber> Layer<S> for Listener {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        struct Message(String);
        impl Visit for Message {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        if *event.metadata().level() <= Level::WARN {
            let mut message = Message(String::new());
            event.record(&mut message);
            WARNINGS.lock().unwrap().push(message.0);
        }
    }
}

fn studio() -> Option<Studio> {
    Studio::open(LogPlugin {
        custom_layer: |_| Some(Box::new(Listener) as BoxedLayer),
        ..default()
    })
}

/// The share of pixels that differ by more than `by` of 255 in some channel.
fn differing(a: &RgbImage, b: &RgbImage, by: u8) -> f64 {
    let apart = |(a, b): (&image::Rgb<u8>, &image::Rgb<u8>)| {
        a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > by)
    };
    let differ = a
        .pixels()
        .zip(b.pixels())
        .filter(|&pair| apart(pair))
        .count();
    differ as f64 / f64::from(a.width() * a.height())
}

/// Every sample runs, with no warnings, and looks different without its feature
/// unless that only saves time. Skipped when there is no GPU.
#[test]
fn samples_do_what_the_guide_says() {
    let Some(mut studio) = studio() else {
        eprintln!("skipped: no GPU");
        return;
    };
    WARNINGS.lock().unwrap().clear();
    // All of them with, first: a kind of warning only comes once.
    let with: Vec<RgbImage> = FEATURES
        .iter()
        .map(|feature| {
            studio.show(feature.with);
            // Long enough for a warning to come.
            studio.run(30);
            let warnings = std::mem::take(&mut *WARNINGS.lock().unwrap());
            assert_eq!(warnings, [""; 0], "{}", feature.name);
            studio.picture()
        })
        .collect();
    for (feature, with) in FEATURES.iter().zip(&with) {
        studio.show(feature.without);
        let without = studio.picture();
        let differ = differing(with, &without, 3);
        println!("{}: {:.1}% of pixels differ", feature.name, 100.0 * differ);
        if feature.shows {
            assert!(differ > 0.005, "{} changes nothing: {differ}", feature.name);
        } else {
            assert!(differ < 0.001, "{} shows: {differ}", feature.name);
        }
    }

    // The ones that aren't a feature's.
    studio.show(usage::test_scene);
    let fine = studio.picture();
    let world = studio.app.world_mut();
    world.insert_resource(usage::Quality::Low);
    features::run(world, usage::set_quality);
    studio.run(10);
    let coarse = studio.picture();
    assert!(
        differing(&fine, &coarse, 3) > 0.005,
        "quality changes nothing"
    );
    studio.show(|world| features::run(world, features::low_shadows::with));
    let shadows = studio.picture();
    studio.show(|world| features::run(world, features::low_shadows::with_occlusion));
    let both = studio.picture();
    assert!(
        differing(&shadows, &both, 3) > 0.005,
        "occlusion adds nothing to shadows"
    );
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every file under `folder` with one of `extensions`.
fn files(folder: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, extensions, found);
        } else if path
            .extension()
            .is_some_and(|e| extensions.iter().any(|x| e == *x))
        {
            found.push(path);
        }
    }
}

/// What's between each `ANCHOR: name` and `ANCHOR_END: name` in a file.
fn regions(text: &str) -> BTreeMap<&str, String> {
    let mut regions = BTreeMap::new();
    let mut open: Vec<(&str, String)> = Vec::new();
    for line in text.lines() {
        if let Some((_, name)) = line.split_once("ANCHOR_END: ") {
            let (opened, region) = open.pop().unwrap_or_else(|| panic!("{name} isn't open"));
            assert_eq!(opened, name, "regions must close in turn");
            assert!(
                regions.insert(name, region).is_none(),
                "{name} is there twice"
            );
        } else if let Some((_, name)) = line.split_once("ANCHOR: ") {
            open.push((name, String::new()));
        } else {
            for (_, region) in &mut open {
                region.push_str(line);
                region.push('\n');
            }
        }
    }
    assert!(open.is_empty(), "never closed: {open:?}");
    regions
}

/// Every quote in the guide is of something, every region marked for it is
/// quoted, and there's no Rust in it that isn't: what it shows always compiles.
/// mdBook lets a name that isn't there by, and shows nothing.
#[test]
fn the_guide_quotes_only_code_that_runs() {
    let mut pages = Vec::new();
    files(&repository().join("book/src"), &["md"], &mut pages);
    assert!(pages.len() > 25, "where has the guide gone?");

    let mut quoted = BTreeSet::new();
    for page in &pages {
        let text = std::fs::read_to_string(page).unwrap();
        let name = page.file_name().unwrap().display();
        let mut fence: Option<bool> = None;
        for line in text.lines() {
            let quote = line
                .strip_prefix("{{#include ")
                .and_then(|rest| rest.strip_suffix("}}"));
            if let Some(quote) = quote {
                let (path, region) = match quote.split_once(':') {
                    Some((path, region)) => (path, Some(region)),
                    None => (quote, None),
                };
                let path = page.parent().unwrap().join(path);
                let path = path
                    .canonicalize()
                    .unwrap_or_else(|e| panic!("{name}: {quote}: {e}"));
                if let Some(region) = region {
                    let source = std::fs::read_to_string(&path).unwrap();
                    let code = regions(&source).remove(region);
                    let code = code.unwrap_or_else(|| panic!("{name}: no region {quote}"));
                    assert!(!code.trim().is_empty(), "{name}: {quote} is empty");
                    quoted.insert((path, region.to_owned()));
                }
            } else if let Some(language) = line.strip_prefix("```") {
                fence = match fence {
                    None => Some(language.starts_with("rust")),
                    Some(_) => None,
                };
            } else {
                assert!(
                    !line.contains("{{#"),
                    "{name}: a quote must have a line to itself: {line}"
                );
                assert_ne!(fence, Some(true), "{name}: Rust that isn't quoted: {line}");
            }
        }
    }

    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut sources = Vec::new();
    files(&examples, &["rs"], &mut sources);
    for source in sources {
        let source = source.canonicalize().unwrap();
        let text = std::fs::read_to_string(&source).unwrap();
        for region in regions(&text).into_keys() {
            let here = (source.clone(), region.to_owned());
            assert!(quoted.contains(&here), "nothing quotes {here:?}");
        }
    }
}

/// Every link and picture in the guide goes somewhere, every page is in its
/// contents, and every feature has a page with both of its pictures.
#[test]
fn the_guide_has_every_feature_and_no_dead_links() {
    let folder = repository().join("book/src");
    let mut pages = Vec::new();
    files(&folder, &["md"], &mut pages);
    let contents = std::fs::read_to_string(folder.join("SUMMARY.md")).unwrap();
    let mut pictures = BTreeSet::new();
    for page in &pages {
        let name = page
            .strip_prefix(&folder)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        assert!(
            name == "SUMMARY.md" || contents.contains(&format!("({name})")),
            "{name} isn't in SUMMARY.md"
        );
        let text = std::fs::read_to_string(page).unwrap();
        for (start, end) in [
            ("](", ')'),
            ("src=\"", '"'),
            ("poster=\"", '"'),
            ("href=\"", '"'),
        ] {
            for link in text.split(start).skip(1) {
                let link = link.split(end).next().unwrap();
                let link = link.split('#').next().unwrap();
                // This page, another site, or the project page, which has the
                // guide in a folder of its own.
                if link.is_empty() || link.contains("://") || link == "../index.html" {
                    continue;
                }
                let to = page.parent().unwrap().join(link);
                assert!(to.exists(), "{name}: {link} isn't there");
                if matches!(start, "src=\"" | "poster=\"") {
                    pictures.insert(to.file_name().unwrap().to_owned());
                }
            }
        }
    }
    for feature in FEATURES {
        for how in ["with", "without"] {
            let picture = format!("{}-{how}.jpg", feature.name);
            assert!(
                pictures.contains(Path::new(&picture).as_os_str()),
                "no page shows {picture}"
            );
        }
    }
}
