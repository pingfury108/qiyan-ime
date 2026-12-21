//! Prepare only the licensed Emoji tables, never the full mixed-symbol database.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use rusqlite::{params, Connection, OpenFlags};
use sha2::{Digest, Sha256};

pub const FILE: &str = "msime-others.db";
pub const VERSION: &str = "dict-v2.1.2";
pub const SOURCE_SHA256: &str = "2a53f91302928c47a45eb2f91aac02d17f0c21c354f0c838eaf1584f702d4206";
const SOURCE_SIZE: usize = 1_323_008;
pub const NOTICES: [&str; 4] = [
    "Qiyan-Emoji-NOTICE.md",
    "Unicode-License-V3.txt",
    "pinyin-data-MIT.txt",
    "python-pinyin-MIT.txt",
];
type Error = Box<dyn std::error::Error>;

pub fn fetch(directory: &Path) -> Result<(), String> {
    let target = directory.join(FILE);
    if target.exists() {
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644))
            .map_err(|e| e.to_string())?;
        validate(&target)?;
        println!("have {FILE} (Emoji only)");
        return Ok(());
    }
    let source = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    let url = format!(
        "https://github.com/metasequoiaime/msime-dictionary/releases/download/{VERSION}/{FILE}"
    );
    let output = Command::new("curl")
        .args(["-fsSL", "--retry", "3", "--max-time", "120", "-o"])
        .arg(source.path())
        .arg(url)
        .output()
        .map_err(|e| e.to_string())?;
    crate::bundle::check_output("download Emoji source", &output)?;
    let bytes = std::fs::read(source.path()).map_err(|e| e.to_string())?;
    verify_source(&bytes)?;
    extract(source.path(), &target).map_err(|e| e.to_string())?;
    println!("prepared {FILE}: Emoji tables only; source verified");
    Ok(())
}

fn verify_source(bytes: &[u8]) -> Result<(), String> {
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if bytes.len() != SOURCE_SIZE || digest != SOURCE_SHA256 {
        return Err("Emoji source size/SHA-256 does not match the pinned release".to_owned());
    }
    Ok(())
}

fn extract(source: &Path, target: &Path) -> Result<(), Error> {
    let input = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let temporary = tempfile::NamedTempFile::new_in(target.parent().ok_or("no data directory")?)?;
    let mut output = Connection::open(temporary.path())?;
    output.execute_batch(
        "CREATE TABLE emoji (
        emoji TEXT PRIMARY KEY, category TEXT NOT NULL, sort_order INTEGER NOT NULL,
        keywords TEXT NOT NULL, pinyin TEXT NOT NULL) WITHOUT ROWID;
        CREATE TABLE emoji_pinyin (key TEXT NOT NULL, emoji TEXT NOT NULL,
        sort_order INTEGER NOT NULL, PRIMARY KEY(key,emoji)) WITHOUT ROWID;
        CREATE TABLE metadata (name TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;",
    )?;
    let transaction = output.transaction()?;
    {
        let mut query = input.prepare(
            "SELECT emoji,category,sort_order,keywords,pinyin FROM emoji ORDER BY emoji",
        )?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        let mut insert = transaction.prepare("INSERT INTO emoji VALUES(?1,?2,?3,?4,?5)")?;
        for row in rows {
            let (emoji, category, order, keywords, pinyin) = row?;
            insert.execute(params![emoji, category, order, keywords, pinyin])?;
        }
        let mut query =
            input.prepare("SELECT key,emoji,sort_order FROM emoji_pinyin ORDER BY key,emoji")?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        let mut insert = transaction.prepare("INSERT INTO emoji_pinyin VALUES(?1,?2,?3)")?;
        for row in rows {
            let (key, emoji, order) = row?;
            insert.execute(params![key, emoji, order])?;
        }
    }
    for (key, value) in [
        ("format_version", "1"),
        ("qiyan_filter", "emoji-only"),
        ("source_version", VERSION),
        ("source_sha256", SOURCE_SHA256),
    ] {
        transaction.execute("INSERT INTO metadata VALUES(?1,?2)", params![key, value])?;
    }
    transaction.commit()?;
    drop(output);
    // The system installer chowns resources to root; the login-user IME must
    // still be able to read this immutable, non-private dictionary.
    std::fs::set_permissions(temporary.path(), std::fs::Permissions::from_mode(0o644))?;
    validate(temporary.path())?;
    temporary.persist(target)?;
    Ok(())
}

pub fn validate(path: &Path) -> Result<(), String> {
    check(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn check(path: &Path) -> Result<(), Error> {
    if std::fs::metadata(path)?.permissions().mode() & 0o004 == 0 {
        return Err("Emoji data must remain readable after root-owned installation".into());
    }
    let database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = database.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
    let tables = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if tables != ["emoji", "emoji_pinyin", "metadata"] {
        return Err(
            "expected Emoji-only tables; full symbol/kaomoji databases are not permitted".into(),
        );
    }
    for (key, value) in [
        ("format_version", "1"),
        ("qiyan_filter", "emoji-only"),
        ("source_version", VERSION),
        ("source_sha256", SOURCE_SHA256),
    ] {
        let actual: String =
            database.query_row("SELECT value FROM metadata WHERE name=?1", [key], |row| {
                row.get(0)
            })?;
        if actual != value {
            return Err(format!("invalid Emoji metadata: {key}").into());
        }
    }
    let integrity: String = database.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    let count: i64 = database.query_row("SELECT count(*) FROM emoji", [], |row| row.get(0))?;
    let aliases: i64 =
        database.query_row("SELECT count(*) FROM emoji_pinyin", [], |row| row.get(0))?;
    let orphans: i64 = database.query_row("SELECT count(*) FROM emoji_pinyin p LEFT JOIN emoji e ON p.emoji=e.emoji WHERE e.emoji IS NULL", [], |row| row.get(0))?;
    if integrity != "ok" || count == 0 || aliases == 0 || orphans != 0 {
        return Err("Emoji tables are empty, corrupt, or contain orphan aliases".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(directory: &Path) -> std::path::PathBuf {
        let path = directory.join("upstream.db");
        let database = Connection::open(&path).unwrap();
        database.execute_batch("CREATE TABLE emoji(emoji TEXT,category TEXT,sort_order INTEGER,keywords TEXT,pinyin TEXT);
            INSERT INTO emoji VALUES('😄','faces',1,'开心 happy','kaixin');
            CREATE TABLE emoji_pinyin(key TEXT,emoji TEXT,sort_order INTEGER);
            INSERT INTO emoji_pinyin VALUES('kaixin','😄',1);
            CREATE TABLE symbol_catalog(secret TEXT);
            INSERT INTO symbol_catalog VALUES('unlicensed-symbol-marker');
            CREATE TABLE kaomoji(secret TEXT);
            INSERT INTO kaomoji VALUES('excluded-kaomoji-marker');").unwrap();
        path
    }

    #[test]
    fn only_emoji_tables_are_extracted_and_the_source_is_unchanged() {
        let directory = tempfile::tempdir().unwrap();
        let source = fixture(directory.path());
        let before = std::fs::read(&source).unwrap();
        let target = directory.path().join(FILE);
        extract(&source, &target).unwrap();
        validate(&target).unwrap();
        assert_eq!(std::fs::read(source).unwrap(), before);
        let bytes = std::fs::read(target).unwrap();
        for excluded in ["unlicensed-symbol-marker", "excluded-kaomoji-marker"] {
            assert!(!bytes
                .windows(excluded.len())
                .any(|window| window == excluded.as_bytes()));
        }
    }

    #[test]
    fn full_databases_and_damaged_filtered_resources_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let source = fixture(directory.path());
        assert!(validate(&source).is_err());
        let target = directory.path().join(FILE);
        extract(&source, &target).unwrap();
        Connection::open(&target)
            .unwrap()
            .execute("DELETE FROM emoji", [])
            .unwrap();
        assert!(validate(&target).is_err());
    }

    #[test]
    fn failed_extraction_preserves_the_previous_output() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("empty.db");
        Connection::open(&source).unwrap();
        let target = directory.path().join(FILE);
        std::fs::write(&target, b"previous").unwrap();
        assert!(extract(&source, &target).is_err());
        assert_eq!(std::fs::read(target).unwrap(), b"previous");
    }

    #[test]
    fn private_resource_permissions_cannot_pass_system_bundle_validation() {
        let directory = tempfile::tempdir().unwrap();
        let source = fixture(directory.path());
        let target = directory.path().join(FILE);
        extract(&source, &target).unwrap();
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o644
        );
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(validate(&target).is_err());
    }

    #[test]
    fn modified_downloads_cannot_pass_the_pinned_digest() {
        assert!(verify_source(b"not the upstream release").is_err());
        assert!(verify_source(&vec![0; SOURCE_SIZE]).is_err());
    }
}
