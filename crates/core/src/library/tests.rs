use std::time::Duration;

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("KCapture-lib-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, seconds: u64) {
        let file = fs::File::create(self.0.join(name)).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn kinds_follow_extension_and_prefix() {
    assert_eq!(kind_of("캡처_1.png"), Some(CaptureKind::Screenshot));
    assert_eq!(kind_of("아무거나.JPG"), Some(CaptureKind::Screenshot));
    assert_eq!(kind_of("스크롤_1.png"), Some(CaptureKind::Scroll));
    assert_eq!(kind_of("강의녹화_1.mp4"), Some(CaptureKind::Recording));
    assert_eq!(kind_of(".숨김.png"), None);
    assert_eq!(kind_of("메모.txt"), None);
    assert_eq!(kind_of("이름없음"), None);
}

#[test]
fn scan_lists_captures_newest_first() {
    let dir = TempDir::new("scan");
    dir.file("a.png", 100);
    dir.file("b.mp4", 300);
    dir.file("스크롤.jpg", 200);
    dir.file("note.txt", 400);
    fs::create_dir(dir.0.join("folder.png")).unwrap();
    let names: Vec<String> = scan(&dir.0).unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["b.mp4", "스크롤.jpg", "a.png"]);
    assert!(scan(&dir.0.join("없음")).unwrap().is_empty());
}

#[test]
fn names_cannot_escape_the_folder() {
    let dir = TempDir::new("escape");
    dir.file("a.png", 1);
    assert!(file_path(&dir.0, "a.png").is_ok());
    for bad in ["../a.png", "x/a.png", "/etc/a.png", "..", "", "a.txt"] {
        assert!(matches!(file_path(&dir.0, bad), Err(LibraryError::BadName)));
    }
    assert!(matches!(
        file_path(&dir.0, "없음.png"),
        Err(LibraryError::Missing(_))
    ));
}

#[test]
fn rename_keeps_extension_and_never_overwrites() {
    let dir = TempDir::new("rename");
    dir.file("a.png", 1);
    dir.file("b.png", 2);
    assert!(matches!(
        rename(&dir.0, "a.png", "b"),
        Err(LibraryError::Exists(_))
    ));
    assert!(matches!(
        rename(&dir.0, "a.png", "../c"),
        Err(LibraryError::BadName)
    ));
    assert_eq!(rename(&dir.0, "a.png", " 새 이름 ").unwrap(), "새 이름.png");
    assert_eq!(rename(&dir.0, "새 이름.png", "c.PNG").unwrap(), "c.PNG");
    assert_eq!(rename(&dir.0, "c.PNG", "d.jpg").unwrap(), "d.jpg.PNG");
    assert!(dir.0.join("b.png").is_file());
    assert_eq!(scan(&dir.0).unwrap().len(), 2);
}
