use anyhow::{bail, Context, Result};
use fourlayer_native::{crypto, model::{Emit, Engine, Event, Layer}, pipeline::{self, Engines}};
use serde::Deserialize;
use std::{io::{self, Read}, path::PathBuf, sync::Arc, time::Instant};
#[derive(Deserialize)]
struct Options { #[serde(default)] password: String, #[serde(default)] passwords: Vec<String>, #[serde(default = "one")] repeat: usize, #[serde(default = "folder")] folder: bool }
fn one() -> usize { 1 }
fn folder() -> bool { true }
fn main() { if let Err(error) = run() { eprintln!("{error:#}"); std::process::exit(1); } }
fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 { bail!("Usage: fourlayer-cli decrypt INPUT OUTPUT | extract INPUT OUTPUT TEMP LAYERS; password options via JSON stdin"); }
    let mut json = String::new(); io::stdin().read_to_string(&mut json)?;
    let options: Options = serde_json::from_str(&json).context("Invalid benchmark options")?;
    let input = PathBuf::from(&args[2]); let output = PathBuf::from(&args[3]);
    if let Some(parent) = output.parent() { std::fs::create_dir_all(parent)?; }
    match args[1].as_str() {
        "decrypt" => {
            let mut times = Vec::new();
            for _ in 0..options.repeat.max(1) {
                let start = Instant::now();
                crypto::decrypt_to_file(&input, &options.password, &output, &|_| {})?;
                times.push(start.elapsed().as_secs_f64()*1000.0);
            }
            println!("{}", serde_json::json!({"implementation":"Rust native", "milliseconds":times, "bytes":std::fs::metadata(&output)?.len()}));
        }
        "extract" => {
            if args.len() < 6 { bail!("extract requires TEMP LAYERS"); }
            let temp = PathBuf::from(&args[4]); std::fs::create_dir_all(&temp)?;
            let layers: usize = args[5].parse()?;
            let plan: Vec<Layer> = (0..layers).map(|i| Layer { number:i+1, engine:if i==0 { Engine::Paranoia } else { Engine::Auto }, password:options.passwords.get(i).cloned().unwrap_or_else(|| if i==0 { options.password.clone() } else { String::new() }) }).collect();
            let emit: Emit = Arc::new(|event| if let Event::Log(text)=event { eprintln!("{text}"); });
            let started = Instant::now(); let engines = Engines::prepare(&temp)?;
            let prepare_ms = started.elapsed().as_secs_f64()*1000.0;
            let stage = Instant::now(); let result = pipeline::run_chain_folder(&engines,&input,&output,&temp,&plan,&[],false,options.folder,&emit);
            let extract_ms = stage.elapsed().as_secs_f64()*1000.0;
            let cleanup = Instant::now();
            let cleaned = std::fs::remove_dir_all(temp.join(".FourLayerExtractor-engine"));
            result?;
            cleaned.context("Clean benchmark engine cache")?;
            println!("{}",serde_json::json!({"implementation":"Rust native", "prepare_ms":prepare_ms,"extract_ms":extract_ms,"cleanup_ms":cleanup.elapsed().as_secs_f64()*1000.0,"total_ms":started.elapsed().as_secs_f64()*1000.0}));
        }
        _ => bail!("Unknown command"),
    }
    Ok(())
}
