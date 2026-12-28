//! Athena's own extensions on a phone that is not there: for the pictures of their pages.
use athena_api::{Sentence, Words};
use athena_app::{
    extensions::{
        self, Extensions,
        page::{Hands, Process, Stop},
    },
    program::Ran,
};
use athena_plugin_api::{Kind, manifest::Grant};
use athena_view::extensions::{Chosen, Place, Unsaved};
use std::{io, path::Path, sync::Arc};

pub type Shelf = athena_view::extensions::Shelf<Phone>;

/// Where `cargo xtask extensions` puts them.
const MADE: &str = "../../target/extensions";

pub struct Phone(Words);

/// The three of them installed and allowed on every device there is, but one right that asks and one that is not given; and
/// one offered again. None when they are not made.
pub fn shelf(words: Words, devices: &[String]) -> Option<Shelf> {
    let home = tempfile::tempdir().unwrap().keep();
    let kept = Extensions::open(&home);
    for id in ["apps", "overview", "screenshot"] {
        let path = Path::new(MADE).join(format!("ro.athena.{id}.wasm"));
        let offer = kept.offer(extensions::read(&path).ok()?).unwrap();
        kept.install(&offer, &offer.digest).unwrap();
        for wish in &offer.extension.manifest.rights {
            let grant = match (id, wish.id.as_str()) {
                ("apps", "delete") => Some(Grant::Ask),
                ("apps", "stop") => None,
                _ => Some(Grant::Always),
            };
            for device in devices {
                kept.allow(&offer.extension.manifest.id, &wish.id, Some(device), grant)
                    .unwrap();
            }
        }
    }
    let shelf = Shelf::new(kept, Arc::new(Phone(words)));
    athena_ui::extensions::Extensions::choose(&shelf);
    Some(shelf)
}

impl Hands for Phone {
    fn start(&self) -> io::Result<Process> {
        let ((from, to), (back, there)) = (io::pipe()?, io::pipe()?);
        std::thread::spawn(move || athena_plugin_runtime::serve(from, there));
        Ok(Process {
            from: Box::new(back),
            to: Box::new(to),
            end: Box::new(|| ()),
        })
    }

    fn run(&self, _: Option<&str>, words: Vec<String>, _: Stop) -> Result<Ran, Sentence> {
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        let text = match words[..] {
            ["getprop"] => concat!(
                "[ro.build.version.release]: [16]\n[ro.build.version.sdk]: [36]\n",
                "[ro.build.version.security_patch]: [2026-06-01]\n[ro.product.manufacturer]: [Google]\n",
                "[ro.product.model]: [Pixel 8]\n[ro.soc.model]: [Tensor G3]\n"
            ),
            ["dumpsys", "battery"] => {
                "  status: 2\n  health: 2\n  level: 64\n  scale: 100\n  temperature: 302\n"
            }
            ["df", ..] => {
                "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/x 118000000 71000000 47000000 61% /data\n"
            }
            ["cat", "/proc/meminfo"] => "MemTotal: 7800000 kB\nMemAvailable: 3100000 kB\n",
            ["cat", "/proc/uptime"] => "409000.5 1.0\n",
            ["pm", "list", .., "-d"] => "package:com.example.shop\n",
            ["pm", "list", ..] => concat!(
                "package:com.example.camera\npackage:com.example.chess\npackage:com.example.mail\n",
                "package:com.example.maps\npackage:com.example.music\npackage:com.example.notes\n",
                "package:com.example.shop\npackage:org.example.reader\n"
            ),
            ["dumpsys", "diskstats"] => concat!(
                "Package Names: [\"com.example.camera\",\"com.example.chess\",\"com.example.mail\",\"com.example.maps\",",
                "\"com.example.music\",\"com.example.notes\",\"com.example.shop\",\"org.example.reader\"]\n",
                "App Sizes: [81000000,24000000,93000000,212000000,64000000,9100000,118000000,31000000]\n",
                "App Data Sizes: [2100000,310000,410000000,1900000000,5200000000,1200000,8800000,640000000]\n",
                "Cache Sizes: [12000000,0,71000000,330000000,410000000,90000,52000000,2000000]\n"
            ),
            ["dumpsys", "package", name] => {
                let text = format!(
                    "Packages:\n  Package [{name}] (1f):\n    versionCode=1 minSdk=30 targetSdk=36\n    versionName=11.4.2\n    \
                     lastUpdateTime=2026-12-19 09:14:02\n    User 0: installed=true\n      firstInstallTime=2026-02-03 18:20:11\n"
                );
                return Ok(Ran {
                    code: Some(0),
                    output: text.into(),
                    ..Ran::default()
                });
            }
            ["screencap", "-p"] => {
                return Ok(Ran {
                    code: Some(0),
                    output: screen(),
                    ..Ran::default()
                });
            }
            _ => "",
        };
        Ok(Ran {
            code: Some(0),
            output: text.into(),
            ..Ran::default()
        })
    }

    fn words(&self) -> Words {
        self.0
    }

    fn changed(&self) {}
}

/// A screen with something on it: a sky that gets lighter, and a hill.
fn screen() -> Vec<u8> {
    let (width, height) = (1080u32, 2400u32);
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let hill = 1700. - 260. * (x as f32 / 1080. * 3.1).sin();
            let light = (y * 120 / height) as u8;
            pixels.extend(if y as f32 > hill {
                [24, 44, 36]
            } else {
                [30 + light / 2, 40 + light / 2, 80 + light]
            });
        }
    }
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    file
}

impl Place for Phone {
    const HERE: Kind = Kind::Computer;

    fn known(&self, _: &str) -> Option<(Kind, String)> {
        Some((Kind::Phone, "Phone".into()))
    }

    fn choose(&self, then: Chosen) {
        let path = Path::new(MADE).join("ro.athena.screenshot.wasm");
        then(extensions::read(&path).map_err(Sentence::quoted));
    }

    fn save(&self, _: &str, _: Vec<u8>, _: Unsaved) {}
}
