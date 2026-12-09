use std::path::Path;

pub fn pre_release_tag(header: &str) -> Option<&str> {
    header.lines().find_map(|line| {
        let name = line
            .trim_start()
            .strip_prefix('#')?
            .trim_start()
            .strip_prefix("define")?
            .trim_start();
        let value = name.strip_prefix("OPENSSL_VERSION_PRE_RELEASE")?;
        if !value.starts_with(char::is_whitespace) {
            return None;
        }
        value.trim().strip_prefix('"')?.strip_suffix('"')
    })
}

pub fn backend_is_supported(
    version: Option<&str>,
    aws_lc: Option<&str>,
    pre_release: Option<&str>,
) -> bool {
    let Some(version) = version.and_then(|value| u64::from_str_radix(value, 16).ok()) else {
        return false;
    };
    aws_lc != Some("true")
        && (0x3050_00a0..0x3060_0000).contains(&version)
        && pre_release == Some("")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let version = std::env::var("DEP_OPENSSL_VERSION_NUMBER").ok();
    let aws_lc = std::env::var("DEP_OPENSSL_AWSLC").ok();
    // OpenSSL 3 reports the same version number for a release and its development builds, so the tag comes from the header.
    let header = std::env::var("DEP_OPENSSL_INCLUDE")
        .ok()
        .and_then(|include| {
            let path = Path::new(&include).join("openssl").join("opensslv.h");
            println!("cargo:rerun-if-changed={}", path.display());
            std::fs::read_to_string(path).ok()
        });
    assert!(
        backend_is_supported(
            version.as_deref(),
            aws_lc.as_deref(),
            header.as_deref().and_then(pre_release_tag)
        ),
        "Declawd requires an OpenSSL 3.5 LTS release from 3.5.10 onwards. Use the pinned source builder or another 3.5 installation. Set OPENSSL_NO_VENDOR=1 and OPENSSL_DIR. See docs/DEVELOPMENT.md."
    );
}
