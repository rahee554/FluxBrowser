//! Tries the pictures on real files: `cargo run -p flux-shell --example files -- <list of paths> [folder for the pictures]`.
//! One line per file: milliseconds, size of the picture or the error, path. A picture is written as raw BGRA.
use std::{sync::Mutex, time::Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let list =
        std::fs::read_to_string(args.next().expect("a file with one path per line")).unwrap();
    let out = args.next();
    let files = Mutex::new(list.lines().enumerate());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let Some((i, path)) = files.lock().unwrap().next() else {
                    break;
                };
                let Ok(bytes) = std::fs::read(path) else {
                    continue;
                };
                let at = Instant::now();
                let p = flux_shell::picture(bytes, 256);
                let ms = at.elapsed().as_millis();
                match p {
                    Ok(p) => {
                        println!("{ms}\t{}x{}\t{path}", p.w, p.h);
                        if let Some(o) = &out {
                            std::fs::write(format!("{o}/{i}-{}x{}.raw", p.w, p.h), &p.data)
                                .unwrap();
                        }
                    }
                    Err(e) => println!("{ms}\t{}\t{path}", e.code()),
                }
            });
        }
    });
}
