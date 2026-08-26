use std::env;
use std::path::Path;
use true_strike::shape::qualification::check_manifest;

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 2 || args[0] != "--check-manifest" {
        eprintln!("usage: shape_qualification --check-manifest <manifest.json>");
        std::process::exit(2);
    }
    match check_manifest(Path::new(&args[1])) {
        Ok(lines) => {
            println!("shape qualification report (algorithm not run)");
            for line in lines {
                println!("{line}");
            }
        }
        Err(error) => {
            eprintln!("manifest rejected: {error}");
            std::process::exit(1);
        }
    }
}
