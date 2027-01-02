mod ico;
mod release;
mod sync_check;

use std::error::Error;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::{env, fs};

type Res<T = ()> = Result<T, Box<dyn Error>>;

fn path_str(path: &Path) -> Res<&str> {
    path.to_str()
        .ok_or_else(|| format!("Non-UTF-8 path: {}", path.display()).into())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let res = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["icns", src, dst] => build_icns(Path::new(src), Path::new(dst)),
        ["ico", src, dst] => ico::build_ico(Path::new(src), Path::new(dst)),
        ["sync-check"] => sync_check::run(),
        ["macos"] => release::Config::from_env("dist/macos").and_then(|cfg| release::cmd_macos(&cfg)),
        ["windows"] => {
            release::Config::from_env("dist/windows").and_then(|cfg| release::cmd_windows(&cfg))
        }
        ["linux"] => {
            release::Config::from_env("dist/linux").and_then(|cfg| release::cmd_linux(&cfg))
        }
        ["prepare", ver] => {
            release::Config::from_env("dist/macos").and_then(|cfg| release::cmd_prepare(&cfg, ver))
        }
        ["publish", ver] => {
            release::Config::from_env("dist/macos").and_then(|cfg| release::cmd_publish(&cfg, ver))
        }
        _ => Err(
            "Usage: xtask <icns <src> <dst>|ico <src> <dst>|sync-check|macos|windows|linux|prepare <ver>|publish <ver>>"
                .into(),
        ),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn run(prog: &str, args: &[&str]) -> Res {
    let status = Command::new(prog).args(args).status()?;
    if !status.success() {
        return Err(format!("Command failed ({status}): {prog} {}", args.join(" ")).into());
    }
    Ok(())
}

fn build_icns(src: &Path, dst: &Path) -> Res {
    const ICONSET_SIZES: [(&str, &str); 10] = [
        ("icon_16x16.png", "16"),
        ("icon_16x16@2x.png", "32"),
        ("icon_32x32.png", "32"),
        ("icon_32x32@2x.png", "64"),
        ("icon_128x128.png", "128"),
        ("icon_128x128@2x.png", "256"),
        ("icon_256x256.png", "256"),
        ("icon_256x256@2x.png", "512"),
        ("icon_512x512.png", "512"),
        ("icon_512x512@2x.png", "1024"),
    ];
    if !src.is_file() {
        return Err(format!("Missing icon PNG: {}", src.display()).into());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let iconset = dst.with_extension("iconset");
    if iconset.exists() {
        fs::remove_dir_all(&iconset)?;
    }
    fs::create_dir_all(&iconset)?;
    let src_str = path_str(src)?;
    for (name, size) in ICONSET_SIZES {
        let out = iconset.join(name);
        run(
            "sips",
            &[
                "-s",
                "format",
                "png",
                "-z",
                size,
                size,
                src_str,
                "--out",
                path_str(&out)?,
            ],
        )?;
    }
    run(
        "iconutil",
        &["-c", "icns", path_str(&iconset)?, "-o", path_str(dst)?],
    )?;
    fs::remove_dir_all(&iconset)?;
    Ok(())
}
