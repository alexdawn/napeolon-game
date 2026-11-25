//! `cargo run --release -p play` then open http://localhost:8077/

use play::api::{find_root, App};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;

fn usage() -> ! {
    eprintln!(
        "usage: play [--port N] [--host ADDR] [--root DIR] [--runs DIR]\n\
         \x20 --port   port to listen on (default 8077)\n\
         \x20 --host   address to bind (default 127.0.0.1; the server has no authentication)\n\
         \x20 --root   repository root with maps/ and viewer/ (default: found from the current directory)\n\
         \x20 --runs   where game logs are written (default <root>/runs/human)"
    );
    std::process::exit(2)
}

fn main() {
    let mut port = 8077u16;
    let mut host = "127.0.0.1".to_string();
    let mut root: Option<PathBuf> = None;
    let mut runs: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--port" => port = val().parse().unwrap_or_else(|_| usage()),
            "--host" => host = val(),
            "--root" => root = Some(PathBuf::from(val())),
            "--runs" => runs = Some(PathBuf::from(val())),
            _ => usage(),
        }
    }
    let root = root
        .or_else(|| std::env::current_dir().ok().and_then(|d| find_root(&d)))
        .or_else(|| find_root(&PathBuf::from(env!("CARGO_MANIFEST_DIR"))))
        .unwrap_or_else(|| {
            eprintln!("can't find the repository root (a directory with maps/ and viewer/); pass --root");
            std::process::exit(1)
        });
    let root = root.canonicalize().unwrap_or(root);
    let runs = runs.unwrap_or_else(|| root.join("runs/human"));
    let listener = TcpListener::bind((host.as_str(), port)).unwrap_or_else(|e| {
        eprintln!("can't listen on {host}:{port}: {e}");
        std::process::exit(1)
    });
    eprintln!("[play] serving {} on http://{host}:{port}/ (logs to {})", root.display(), runs.display());
    eprintln!("[play] open http://localhost:{port}/viewer/play.html");
    play::http::serve(Arc::new(App::new(root, runs)), listener);
}
