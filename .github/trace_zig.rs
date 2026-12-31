// Temporary diagnostic for PR #17. libghostty-vt-sys invokes $ZIG build ... .
use std::{env, process::Command};

fn main() {
    let runner = env::current_exe()
        .unwrap()
        .with_file_name(format!("maker-trace{}", env::consts::EXE_SUFFIX));
    let output = Command::new("zig").arg("env").output().unwrap();
    assert!(output.status.success());
    let info = String::from_utf8(output.stdout).unwrap();
    let path = |key: &str| {
        info.lines()
            .find_map(|line| line.trim().strip_prefix(&format!(".{key} = \"")))
            .unwrap()
            .trim_end_matches("\",")
            .replace(r"\\", r"\")
    };
    let lib = path("lib_dir");
    let mut args = env::args_os().skip(1);
    let cmd = args.next().unwrap();
    let mut child = if cmd == "--prepare" {
        let mut zig = Command::new("zig");
        zig.arg("build-exe")
            .arg(format!("{lib}/compiler/Maker.zig"))
            .args([
                "-O",
                "ReleaseFast",
                "-fno-strip",
                "-fno-omit-frame-pointer",
                "-funwind-tables",
            ])
            .arg(format!("-femit-bin={}", runner.display()));
        zig
    } else {
        assert_eq!(cmd, "build");
        let mut maker = Command::new(runner);
        maker
            .arg(cmd)
            .arg(format!("--zig-lib={lib}"))
            .arg(format!("--zig={}", path("zig_exe")))
            .arg(format!("--global-cache={}", path("global_cache_dir")))
            .arg("--seed=0xb8e12419") // Failed Windows invocation in CI #76.
            .args(args);
        maker
    };
    eprintln!("{child:?}");
    std::process::exit(child.status().unwrap().code().unwrap_or(1));
}
