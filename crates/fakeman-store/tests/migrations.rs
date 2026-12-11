//! Upgrade tests for every schema version, driven by the files in `migrations/` and
//! `tests/fixtures/schema/`. Adding a migration extends the matrix on its own and fails
//! until a fixture for the new version exists.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fakeman_store::{Error, SCHEMA_VERSION, Store};
use rusqlite::Connection;
use rusqlite::types::Value;

type Snapshot = BTreeMap<String, (Vec<String>, Vec<Vec<Value>>)>;

fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The migration scripts in order; version `n` is the first `n` of them.
fn migrations() -> Vec<String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(crate_dir().join("migrations"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect()
}

fn fixture(version: usize) -> String {
    let path = crate_dir()
        .join("tests/fixtures/schema")
        .join(format!("v{version}.sql"));
    std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "schema version {version} has no fixture; add {} with representative rows",
            path.display()
        )
    })
}

/// Builds a database file at `version` the way that version of fakeman left it, with the
/// fixture rows for that version.
fn build_at(path: &Path, version: usize) {
    let scripts = migrations();
    let raw = Connection::open(path).unwrap();
    for script in &scripts[..version] {
        raw.execute_batch(script).unwrap();
    }
    raw.pragma_update(None, "user_version", version as i64)
        .unwrap();
    raw.execute_batch(&fixture(version)).unwrap();
}

fn user_version(conn: &Connection) -> i64 {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

fn tables(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
        ))
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn rows(conn: &Connection, table: &str, columns: &[String]) -> Vec<Vec<Value>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM {table} ORDER BY rowid",
            columns.join(", ")
        ))
        .unwrap();
    stmt.query_map([], |r| (0..columns.len()).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// Every table with its columns and rows.
fn snapshot(conn: &Connection) -> Snapshot {
    tables(conn)
        .into_iter()
        .map(|table| {
            let columns = columns(conn, &table);
            let rows = rows(conn, &table, &columns);
            (table, (columns, rows))
        })
        .collect()
}

#[test]
fn every_schema_version_upgrades_to_the_latest_and_keeps_its_data() {
    let latest = migrations().len();
    assert_eq!(latest, SCHEMA_VERSION as usize);

    for version in 0..=latest {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fakeman.db");

        if version == 0 {
            let store = Store::open(&path).unwrap();
            assert_eq!(
                store.list_endpoints().unwrap().len(),
                1,
                "a new database gets the sample endpoint"
            );
            drop(store);
            let raw = Connection::open(&path).unwrap();
            assert_eq!(user_version(&raw), i64::from(SCHEMA_VERSION));
            continue;
        }

        build_at(&path, version);
        let before = {
            let raw = Connection::open(&path).unwrap();
            let before = snapshot(&raw);
            for (table, (_, rows)) in &before {
                assert!(
                    !rows.is_empty(),
                    "fixture v{version}.sql has no rows in {table}; cover every table"
                );
            }
            before
        };

        let store = Store::open(&path).unwrap();
        let listed = store.list_endpoints().unwrap();
        assert_eq!(listed.len(), before["endpoints"].1.len(), "v{version}");
        for summary in &listed {
            store.get_endpoint(summary.id).unwrap_or_else(|e| {
                panic!("v{version}: endpoint {} failed to load: {e}", summary.id)
            });
        }
        drop(store);

        let raw = Connection::open(&path).unwrap();
        assert_eq!(user_version(&raw), i64::from(SCHEMA_VERSION), "v{version}");
        for (table, (columns, rows)) in &before {
            assert!(
                tables(&raw).contains(table),
                "v{version}: table {table} was dropped"
            );
            assert_eq!(
                &self::rows(&raw, table, columns),
                rows,
                "v{version}: rows in {table} changed during the upgrade"
            );
        }
        drop(raw);

        let reopened = Store::open(&path).unwrap();
        assert_eq!(reopened.list_endpoints().unwrap(), listed, "v{version}");
    }
}

#[test]
fn newer_schema_is_refused_and_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fakeman.db");
    let latest = migrations().len();
    build_at(&path, latest);
    let newer = i64::from(SCHEMA_VERSION) + 1;
    {
        let raw = Connection::open(&path).unwrap();
        raw.execute_batch("CREATE TABLE from_the_future (id INTEGER PRIMARY KEY);")
            .unwrap();
        raw.pragma_update(None, "user_version", newer).unwrap();
    }
    let bytes = std::fs::read(&path).unwrap();

    let error = match Store::open(&path) {
        Ok(_) => panic!("a newer database opened"),
        Err(error) => error,
    };
    assert!(
        matches!(error, Error::NewerSchema { found, supported } if found == newer && supported == SCHEMA_VERSION),
        "unexpected error: {error:?}"
    );
    assert!(
        error
            .to_string()
            .contains("database was created by a newer fakeman"),
        "{error}"
    );

    assert_eq!(
        std::fs::read(&path).unwrap(),
        bytes,
        "the database file changed"
    );
    let raw = Connection::open(&path).unwrap();
    let mode: String = raw
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "delete", "the journal mode was switched");
    assert_eq!(user_version(&raw), newer);
}
