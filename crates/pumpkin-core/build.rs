use std::process::Command;

fn main() -> Result<(), String> {
    let revision_file = std::path::Path::new("../../.vantage-source-revision");
    let revision = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .or_else(|| {
            std::fs::read_to_string(revision_file)
                .ok()
                .map(|s| s.trim().to_owned())
        })
        .filter(|hash| hash.len() == 40 && hash.bytes().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or_else(|| "unknown".to_owned());
    let git_hash_short = revision.get(..7).unwrap_or(&revision).to_owned();
    let git_hash_full = revision;

    println!("cargo::rerun-if-env-changed=VANTAGE_BUILD");
    let (label, info, build_id) = match std::env::var("VANTAGE_BUILD") {
        Ok(id) => {
            let (prefix, number) = id.split_at_checked(1).ok_or("expected bN or nN")?;
            let number = number
                .parse::<std::num::NonZeroU64>()
                .map_err(|_| "expected a positive build number")?;
            let channel = match prefix {
                "b" => "Build",
                "n" => "Nightly",
                _ => return Err("expected bN or nN".into()),
            };
            let label = format!("{channel} #{number}");
            let info = format!("{label} ({git_hash_short})");
            (label, info, id)
        }
        Err(std::env::VarError::NotUnicode(_)) => return Err("non-Unicode VANTAGE_BUILD".into()),
        Err(std::env::VarError::NotPresent) => {
            let label = format!("dev-{git_hash_short}");
            (label.clone(), label, "dev".to_string())
        }
    };
    println!("cargo::rustc-env=VANTAGE_BUILD_ID={build_id}");
    println!("cargo::rustc-env=VANTAGE_LABEL={label}");
    println!("cargo::rustc-env=VANTAGE_INFO={info}");

    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let rustc_version = match Command::new(rustc).arg("--version").output() {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .trim()
            .strip_prefix("rustc ")
            .unwrap_or("")
            .to_string(),
        _ => "unknown".to_string(),
    };

    if std::path::Path::new("../../.git/HEAD").exists() {
        println!("cargo::rerun-if-changed=../../.git/HEAD");
        println!("cargo::rerun-if-changed=../../.git/refs/heads/");
    } else if revision_file.exists() {
        println!("cargo::rerun-if-changed=../../.vantage-source-revision");
    }
    println!("cargo::rustc-env=GIT_HASH={git_hash_short}");
    println!("cargo::rustc-env=GIT_HASH_FULL={git_hash_full}");
    println!("cargo::rustc-env=RUSTC_VERSION={rustc_version}");
    Ok(())
}
