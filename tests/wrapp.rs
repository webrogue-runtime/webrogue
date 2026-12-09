#[test]
fn empty_wrapp_is_stable() {
    let empty_webrogue_json_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty/webrogue.json");
    let empty_wrapp_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty/empty.wrapp");
    let mut empty_wrapp = Vec::new();
    webrogue_vfs::archive(
        &webrogue_vfs::VFS::build_real(&empty_webrogue_json_path).unwrap(),
        &mut empty_wrapp,
        webrogue_vfs::ArchiveOptions {
            wasm: webrogue_vfs::ArchiveWasmAction::Keep,
        },
    )
    .unwrap();

    if std::env::var("WEBROGUE_BLESS_TESTS").is_ok() {
        std::fs::write(empty_wrapp_path, empty_wrapp).unwrap()
    } else {
        let expected_wrapp = std::fs::read(empty_wrapp_path).unwrap();
        assert_eq!(empty_wrapp, expected_wrapp);
    }
}

#[test]
fn wrapp_breeding() {
    let wrapp_paths = vec![
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty/webrogue.json"),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cpu_rendering/webrogue.json"),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/persistence/webrogue.json"),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/resources/webrogue.json"),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stdio/webrogue.json"),
    ];
    for wrapp_path in wrapp_paths {
        let vfs = webrogue_vfs::VFS::build_real(&wrapp_path).unwrap();
        let mut wrapp = Vec::new();
        webrogue_vfs::archive(
            &vfs,
            &mut wrapp,
            webrogue_vfs::ArchiveOptions {
                wasm: webrogue_vfs::ArchiveWasmAction::Keep,
            },
        )
        .unwrap();

        let new_vfs =
            webrogue_vfs::VFS::build_from_wrapp_blob(Box::new(std::io::Cursor::new(wrapp.clone())))
                .unwrap();

        let mut new_wrapp = Vec::new();
        webrogue_vfs::archive(
            &new_vfs,
            &mut new_wrapp,
            webrogue_vfs::ArchiveOptions {
                wasm: webrogue_vfs::ArchiveWasmAction::Keep,
            },
        )
        .unwrap();

        assert_eq!(wrapp, new_wrapp);
    }
}
