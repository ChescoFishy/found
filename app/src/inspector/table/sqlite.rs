//! Databases of SQLite, with the library that is part of macOS. They are opened
//! as files that never change, so nothing is locked, repaired or written next to
//! them, whoever has them open.
use super::*;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    os::unix::ffi::OsStrExt,
    ptr::null_mut,
    time::{Duration, Instant},
};

#[repr(C)]
struct Handle {
    _own: [u8; 0],
}
#[repr(C)]
struct Statement {
    _own: [u8; 0],
}
#[link(name = "sqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(
        name: *const c_char,
        db: *mut *mut Handle,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close(db: *mut Handle) -> c_int;
    fn sqlite3_limit(db: *mut Handle, id: c_int, to: c_int) -> c_int;
    fn sqlite3_progress_handler(
        db: *mut Handle,
        steps: c_int,
        ask: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
        about: *mut c_void,
    );
    fn sqlite3_prepare_v2(
        db: *mut Handle,
        sql: *const c_char,
        len: c_int,
        out: *mut *mut Statement,
        rest: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(s: *mut Statement) -> c_int;
    fn sqlite3_finalize(s: *mut Statement) -> c_int;
    fn sqlite3_column_count(s: *mut Statement) -> c_int;
    fn sqlite3_column_name(s: *mut Statement, n: c_int) -> *const c_char;
    fn sqlite3_column_type(s: *mut Statement, n: c_int) -> c_int;
    fn sqlite3_column_text(s: *mut Statement, n: c_int) -> *const u8;
    fn sqlite3_column_bytes(s: *mut Statement, n: c_int) -> c_int;
}
const ROW: c_int = 100;
const DONE: c_int = 101;
const READ_ONLY: c_int = 1;
const URI: c_int = 0x40;
/// Each connection is used by one thread.
const NO_MUTEX: c_int = 0x8000;
/// The most bytes a value may have, or a row.
const LENGTH: c_int = 0;
/// A view can ask for more than anyone waits for.
const PATIENCE: Duration = Duration::from_secs(3);
/// Tables to choose from.
const TABLES: usize = 500;

struct Asked<'a> {
    stop: &'a archive::Stop,
    until: Instant,
}
unsafe extern "C" fn give_up(about: *mut c_void) -> c_int {
    // SAFETY: it is the one set below, which outlives the connection.
    let asked = unsafe { &*about.cast::<Asked>() };
    (Instant::now() > asked.until || asked.stop.is_asked()).into()
}
struct Database(*mut Handle);
impl Drop for Database {
    fn drop(&mut self) {
        // SAFETY: opened below, and every statement is finished before.
        unsafe { sqlite3_close(self.0) };
    }
}
struct Query<'a>(*mut Statement, std::marker::PhantomData<&'a Database>);
impl Drop for Query<'_> {
    fn drop(&mut self) {
        // SAFETY: prepared below, and finished only here.
        unsafe { sqlite3_finalize(self.0) };
    }
}
impl Database {
    fn open(path: &Path) -> Option<Self> {
        let mut name = String::from("file:");
        for b in path.as_os_str().as_bytes() {
            match b {
                b'/' | b'-' | b'_' | b'.' => name.push(*b as char),
                b if b.is_ascii_alphanumeric() => name.push(*b as char),
                b => name.push_str(&format!("%{b:02X}")),
            }
        }
        // Read-only alone would still make a -shm for one with a -wal.
        name.push_str("?mode=ro&immutable=1");
        let name = CString::new(name).ok()?;
        let mut db = null_mut();
        let flags = READ_ONLY | URI | NO_MUTEX;
        // SAFETY: both strings and the place for the answer are there.
        let done = unsafe { sqlite3_open_v2(name.as_ptr(), &mut db, flags, std::ptr::null()) };
        // Even one that failed has to be closed.
        let db = (!db.is_null()).then(|| Self(db))?;
        unsafe { sqlite3_limit(db.0, LENGTH, 64 << 20) };
        (done == 0).then_some(db)
    }
    fn query(&self, sql: &str) -> Option<Query<'_>> {
        let sql = CString::new(sql).ok()?;
        let mut out = null_mut();
        // SAFETY: the connection is open and the text ends in a zero.
        let done =
            unsafe { sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut out, std::ptr::null_mut()) };
        let query = (!out.is_null()).then(|| Query(out, Default::default()))?;
        (done == 0).then_some(query)
    }
}
impl Query<'_> {
    fn step(&self) -> c_int {
        unsafe { sqlite3_step(self.0) }
    }
    fn heads(&self) -> Vec<String> {
        // SAFETY: only columns it has, and each name is copied at once.
        let count = unsafe { sqlite3_column_count(self.0) };
        (0..count)
            .map(|n| unsafe {
                let name = sqlite3_column_name(self.0, n);
                if name.is_null() {
                    return String::new();
                }
                CStr::from_ptr(name).to_string_lossy().into_owned()
            })
            .collect()
    }
    fn text(&self, n: c_int) -> String {
        // SAFETY: the length is asked after the text, as SQLite wants, and both
        // hold until the next step.
        unsafe {
            let text = sqlite3_column_text(self.0, n);
            let len = sqlite3_column_bytes(self.0, n);
            if text.is_null() || len <= 0 {
                return String::new();
            }
            // Four bytes are the most a letter takes.
            let kept = (len as usize).min(LONG * 4 + 4);
            String::from_utf8_lossy(std::slice::from_raw_parts(text, kept)).into_owned()
        }
    }
    fn cell(&self, n: c_int) -> Cell {
        match unsafe { sqlite3_column_type(self.0, n) } {
            1 | 2 => Cell::new(&self.text(n), Sort::Number),
            4 => {
                let len = unsafe { sqlite3_column_bytes(self.0, n) };
                let size = platform::bytes(Some(len.max(0) as u64));
                Cell::new(&format!("‹{size}›"), Sort::Words)
            }
            5 => Cell::nothing(),
            _ => Cell::new(&self.text(n), Sort::Words),
        }
    }
}
pub fn read(path: &Path, wanted: Option<&str>, stop: &archive::Stop) -> Option<Table> {
    let _unnoticed = found_core::sys::Unnoticed::new();
    let asked = Asked {
        stop,
        until: Instant::now() + PATIENCE,
    };
    let db = Database::open(path)?;
    let about: *const Asked = &asked;
    // SAFETY: `asked` was made before the connection, so it goes after it.
    unsafe { sqlite3_progress_handler(db.0, 2000, Some(give_up), about.cast_mut().cast()) };
    // What a file has in it must not run anything but what is asked here.
    db.query("PRAGMA trusted_schema = OFF")?.step();
    let mut names = vec![];
    {
        let all = db.query(
            "SELECT name FROM sqlite_master WHERE type IN ('table', 'view') \
             AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY type, name COLLATE NOCASE",
        )?;
        loop {
            match all.step() {
                ROW if names.len() < TABLES => names.push(all.text(0)),
                ROW | DONE => break,
                _ => return None,
            }
        }
    }
    let chosen = names.iter().position(|n| Some(n.as_str()) == wanted);
    let chosen = chosen.unwrap_or(0);
    let behind = {
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        Path::new(&wal).metadata().is_ok_and(|m| m.len() > 0)
    };
    let mut table = match names.get(chosen) {
        Some(name) => rows(&db, name),
        None => Table::default(),
    };
    (table.names, table.chosen, table.behind) = (names, chosen, behind);
    Some(table)
}
fn rows(db: &Database, name: &str) -> Table {
    let sql = format!(
        "SELECT * FROM \"{}\" LIMIT {}",
        name.replace('"', "\"\""),
        ROWS + 1
    );
    // Some need an extension that isn't here. The others can still be chosen.
    let Some(all) = db.query(&sql) else {
        return Table::default();
    };
    let heads = all.heads();
    let count = heads.len().min(COLUMNS) as c_int;
    let mut rows = vec![];
    let more = loop {
        match all.step() {
            ROW => rows.push((0..count).map(|n| all.cell(n)).collect()),
            DONE => break false,
            // Damaged, or it took too long: what came before that is there.
            _ => break true,
        }
    };
    Table::new(heads, rows, more)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Folder(PathBuf);
    impl Folder {
        fn new(label: &str) -> Self {
            let name = format!("found-sqlite-{label} #1? 100%-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn run(&self, sql: &str) -> PathBuf {
            let path = self.0.join("a.db");
            let done = std::process::Command::new("/usr/bin/sqlite3")
                .arg(&path)
                .arg(sql)
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
            path
        }
        fn files(&self) -> Vec<(String, Vec<u8>)> {
            let all = std::fs::read_dir(&self.0).unwrap().flatten();
            let mut all: Vec<_> = all
                .map(|e| (name(&e.path()), std::fs::read(e.path()).unwrap()))
                .collect();
            all.sort();
            all
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn shown(path: &Path, wanted: Option<&str>) -> (Vec<String>, Vec<String>) {
        let table = super::super::read(path, wanted, &Default::default()).unwrap();
        let line = |row: &Vec<Cell>| {
            let cells: Vec<_> = row.iter().map(|c| c.text.as_ref()).collect();
            cells.join("|")
        };
        (table.names.clone(), table.rows.iter().map(line).collect())
    }
    #[::core::prelude::v1::test]
    fn a_database_shows_its_tables() {
        let f = Folder::new("tables");
        let path = f.run(
            "CREATE TABLE users(id INTEGER PRIMARY KEY, name TEXT, x BLOB);\
             INSERT INTO users VALUES (1, 'Ana', NULL), (2, 'Luis', x'0011');\
             CREATE TABLE \"odd \"\" name\"(a); INSERT INTO \"odd \"\" name\" VALUES (1.5);\
             CREATE VIEW both AS SELECT count(*) AS n FROM users;",
        );
        let (names, rows) = shown(&path, None);
        assert_eq!(names, ["odd \" name", "users", "both"]);
        assert_eq!(rows, ["1.5"]);
        let (_, rows) = shown(&path, Some("users"));
        assert_eq!(rows[0], "1|Ana|");
        assert!(rows[1].starts_with("2|Luis|‹2"), "{rows:?}");
        assert_eq!(shown(&path, Some("both")).1, ["2"]);
        // Only by its name it is none.
        std::fs::write(f.0.join("b.db"), "words").unwrap();
        let read = |name: &str| super::super::read(&f.0.join(name), None, &Default::default());
        assert!(read("b.db").is_none());
        // Damaged it says nothing, or what can still be read.
        let mut bytes = std::fs::read(&path).unwrap();
        bytes[100..].fill(0xFF);
        std::fs::write(f.0.join("c.db"), &bytes).unwrap();
        assert!(read("c.db").is_none());
    }
    #[::core::prelude::v1::test]
    fn nothing_is_written_next_to_a_database() {
        let f = Folder::new("quiet");
        // As an app leaves it that is still running, or that crashed.
        let path = f.run("PRAGMA journal_mode=WAL; CREATE TABLE a(n); INSERT INTO a VALUES (1);");
        std::fs::write(f.0.join("a.db-wal"), "not merged yet").unwrap();
        let before = f.files();
        let table = super::super::read(&path, None, &Default::default()).unwrap();
        assert!(table.behind);
        assert_eq!(table.rows.len(), 1);
        assert_eq!(f.files(), before);
        // The one of macOS leaves these behind by itself.
        for left in ["a.db-wal", "a.db-shm"] {
            let _ = std::fs::remove_file(f.0.join(left));
        }
        let before = f.files();
        assert_eq!(before.len(), 1);
        shown(&path, None);
        assert_eq!(f.files(), before);
    }
    #[::core::prelude::v1::test]
    fn a_view_without_an_end_is_given_up() {
        let f = Folder::new("endless");
        let path = f.run(
            "CREATE VIEW v AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) \
             SELECT count(*) FROM n;",
        );
        let started = Instant::now();
        let (names, rows) = shown(&path, None);
        assert_eq!((names.len(), rows.len()), (1, 0));
        assert!(started.elapsed() < PATIENCE * 3);
    }
}
