#[allow(dead_code)]
#[path = "../build.rs"]
mod build_policy;

#[test]
fn accepts_openssl_lts_releases_from_3_5_10() {
    for version in ["305000a0", "305000b0", "305001f0"] {
        assert!(build_policy::backend_is_supported(
            Some(version),
            None,
            Some("")
        ));
    }
}

#[test]
fn rejects_old_unsupported_and_development_backends() {
    for version in [
        None,
        Some("invalid"),
        Some("30500090"),
        Some("30600030"),
        Some("40000000"),
    ] {
        assert!(!build_policy::backend_is_supported(version, None, Some("")));
    }
    for pre_release in [None, Some("-dev"), Some("-beta1")] {
        assert!(!build_policy::backend_is_supported(
            Some("305000a0"),
            None,
            pre_release
        ));
    }
    assert!(!build_policy::backend_is_supported(
        Some("305000a0"),
        Some("true"),
        Some("")
    ));
}

#[test]
fn reads_the_pre_release_tag_from_the_version_header() {
    let release = "/* Could be: #define OPENSSL_VERSION_PRE_RELEASE \"-alpha.1\" */\n# define OPENSSL_VERSION_PRE_RELEASE \"\"\n";
    assert_eq!(build_policy::pre_release_tag(release), Some(""));
    assert_eq!(
        build_policy::pre_release_tag("#define OPENSSL_VERSION_PRE_RELEASE \"-dev\"\r\n"),
        Some("-dev")
    );
    for header in [
        "",
        "# define _OPENSSL_VERSION_PRE_RELEASE 0x0L\n",
        "# define OPENSSL_VERSION_PRE_RELEASE_STR \"\"\n",
        "# define OPENSSL_VERSION_PRE_RELEASE\n",
    ] {
        assert_eq!(build_policy::pre_release_tag(header), None);
    }
}
