use crate::types::{AppNote, MemoryItem, Mode, Routine, StepKind, StepRecord, StepStatus, Task, TaskStatus};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::sync::Mutex;

pub struct Store {
    conn: Mutex<Connection>,
}

fn enum_str<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "\"info\"".into()).trim_matches('"').to_string()
}

fn parse_enum<T: serde::de::DeserializeOwned>(s: &str, fallback: T) -> T {
    serde_json::from_str(&format!("\"{s}\"")).unwrap_or(fallback)
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        let conn = if path.to_string_lossy() == ":memory:" {
            Connection::open_in_memory().map_err(|e| e.to_string())?
        } else {
            Connection::open(path).map_err(|e| e.to_string())?
        };
        let s = Self { conn: Mutex::new(conn) };
        s.init()?;
        Ok(s)
    }

    fn init(&self) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS tasks (
               id TEXT PRIMARY KEY, title TEXT NOT NULL, prompt TEXT NOT NULL, mode TEXT NOT NULL,
               source TEXT NOT NULL DEFAULT '', target_app TEXT, status TEXT NOT NULL,
               summary TEXT, created_at INTEGER NOT NULL, finished_at INTEGER, duration_ms INTEGER,
               routine_saved INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS steps (
               id INTEGER PRIMARY KEY AUTOINCREMENT, task_id TEXT NOT NULL, idx INTEGER NOT NULL,
               kind TEXT NOT NULL, text TEXT NOT NULL, detail TEXT, status TEXT NOT NULL,
               started_at INTEGER, duration_ms INTEGER, observed_via TEXT
             );
             CREATE INDEX IF NOT EXISTS idx_steps_task ON steps(task_id, idx);
             CREATE TABLE IF NOT EXISTS routines (
               id TEXT PRIMARY KEY, name TEXT NOT NULL, prompt TEXT NOT NULL, target_app TEXT,
               steps_json TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS app_notes (
               id INTEGER PRIMARY KEY AUTOINCREMENT, app_key TEXT NOT NULL, app_name TEXT NOT NULL,
               content TEXT NOT NULL, position INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS memories (
               id INTEGER PRIMARY KEY AUTOINCREMENT, content TEXT NOT NULL, created_at INTEGER NOT NULL
             );",
        ).map_err(|e| e.to_string())
    }

    // ---------- tasks ----------
    pub fn create_task(&self, t: &Task) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO tasks (id,title,prompt,mode,source,target_app,status,summary,created_at,finished_at,duration_ms,routine_saved)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![t.id, t.title, t.prompt, enum_str(&t.mode), t.source, t.target_app, enum_str(&t.status), t.summary, t.created_at, t.finished_at, t.duration_ms, t.routine_saved as i64],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_task(&self, t: &Task) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        let n = c.execute(
            "UPDATE tasks SET title=?2, mode=?3, target_app=?4, status=?5, summary=?6, finished_at=?7, duration_ms=?8, routine_saved=?9 WHERE id=?1",
            params![t.id, t.title, enum_str(&t.mode), t.target_app, enum_str(&t.status), t.summary, t.finished_at, t.duration_ms, t.routine_saved as i64],
        ).map_err(|e| e.to_string())?;
        if n == 0 { return Err(format!("任务 {} 不存在", t.id)); }
        Ok(())
    }

    pub fn finish_task(&self, id: &str, status: TaskStatus, summary: &str, finished_at: i64) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE tasks SET status=?2, summary=?3, finished_at=?4, duration_ms=?4 - created_at WHERE id=?1",
            params![id, enum_str(&status), summary, finished_at],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_task(&self, id: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute("DELETE FROM steps WHERE task_id=?1", params![id]).map_err(|e| e.to_string())?;
        c.execute("DELETE FROM tasks WHERE id=?1", params![id]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_task(&self, id: &str) -> Option<Task> {
        let c = self.conn.lock().unwrap();
        let mut t = c.query_row(
            "SELECT id,title,prompt,mode,source,target_app,status,summary,created_at,finished_at,duration_ms,routine_saved FROM tasks WHERE id=?1",
            params![id],
            |r| Ok(Task {
                id: r.get(0)?, title: r.get(1)?, prompt: r.get(2)?, mode: parse_enum(&r.get::<_, String>(3)?, Mode::Background),
                source: r.get(4)?, target_app: r.get(5)?, status: parse_enum(&r.get::<_, String>(6)?, TaskStatus::Pending),
                summary: r.get(7)?, created_at: r.get(8)?, finished_at: r.get(9)?, duration_ms: r.get(10)?,
                routine_saved: r.get::<_, i64>(11)? != 0, steps: vec![],
            }),
        ).optional().ok().flatten()?;
        t.steps = self.steps_for(&c, id);
        Some(t)
    }

    fn steps_for(&self, c: &Connection, task_id: &str) -> Vec<StepRecord> {
        let mut st = match c.prepare("SELECT id,task_id,idx,kind,text,detail,status,started_at,duration_ms,observed_via FROM steps WHERE task_id=?1 ORDER BY idx ASC, id ASC") { Ok(s) => s, Err(_) => return vec![] };
        let rows = st.query_map(params![task_id], |r| Ok(StepRecord {
            id: r.get(0)?, task_id: r.get(1)?, idx: r.get(2)?,
            kind: parse_enum(&r.get::<_, String>(3)?, StepKind::Info), text: r.get(4)?, detail: r.get(5)?,
            status: parse_enum(&r.get::<_, String>(6)?, StepStatus::Pending), started_at: r.get(7)?, duration_ms: r.get(8)?, observed_via: r.get(9)?,
        })).ok();
        rows.map(|it| it.filter_map(|r| r.ok()).collect()).unwrap_or_default()
    }

    pub fn list_tasks(&self, query: Option<&str>) -> Vec<Task> {
        let c = self.conn.lock().unwrap();
        let q = query.map(|s| s.trim()).filter(|s| !s.is_empty());
        let mut out = Vec::new();
        let build = |r: &rusqlite::Row| -> rusqlite::Result<Task> {
            Ok(Task {
                id: r.get(0)?, title: r.get(1)?, prompt: r.get(2)?, mode: parse_enum(&r.get::<_, String>(3)?, Mode::Background),
                source: r.get(4)?, target_app: r.get(5)?, status: parse_enum(&r.get::<_, String>(6)?, TaskStatus::Pending),
                summary: r.get(7)?, created_at: r.get(8)?, finished_at: r.get(9)?, duration_ms: r.get(10)?,
                routine_saved: r.get::<_, i64>(11)? != 0, steps: vec![],
            })
        };
        let sql_all = "SELECT id,title,prompt,mode,source,target_app,status,summary,created_at,finished_at,duration_ms,routine_saved FROM tasks ORDER BY created_at DESC LIMIT 300";
        if let Some(q) = q {
            let like = format!("%{}%", q.replace('%', "").replace('_', ""));
            if let Ok(mut st) = c.prepare("SELECT id,title,prompt,mode,source,target_app,status,summary,created_at,finished_at,duration_ms,routine_saved FROM tasks WHERE title LIKE ?1 OR prompt LIKE ?1 OR summary LIKE ?1 ORDER BY created_at DESC LIMIT 300") {
                if let Ok(rows) = st.query_map(params![like], build) { out.extend(rows.filter_map(|r| r.ok())); }
            }
        } else if let Ok(mut st) = c.prepare(sql_all) {
            if let Ok(rows) = st.query_map([], build) { out.extend(rows.filter_map(|r| r.ok())); }
        }
        out
    }

    // ---------- steps ----------
    pub fn add_step(&self, s: &mut StepRecord) -> Result<i64, String> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO steps (task_id,idx,kind,text,detail,status,started_at,duration_ms,observed_via) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![s.task_id, s.idx, enum_str(&s.kind), s.text, s.detail, enum_str(&s.status), s.started_at, s.duration_ms, s.observed_via],
        ).map_err(|e| e.to_string())?;
        let id = c.last_insert_rowid();
        s.id = id;
        Ok(id)
    }

    pub fn update_step(&self, s: &StepRecord) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE steps SET text=?2, detail=?3, status=?4, started_at=?5, duration_ms=?6, observed_via=?7 WHERE id=?1",
            params![s.id, s.text, s.detail, enum_str(&s.status), s.started_at, s.duration_ms, s.observed_via],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---------- routines ----------
    pub fn upsert_routine(&self, r: &Routine) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        let steps = serde_json::to_string(&r.steps).map_err(|e| e.to_string())?;
        c.execute(
            "INSERT INTO routines (id,name,prompt,target_app,steps_json,enabled,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, prompt=excluded.prompt, target_app=excluded.target_app, steps_json=excluded.steps_json, enabled=excluded.enabled, updated_at=excluded.updated_at",
            params![r.id, r.name, r.prompt, r.target_app, steps, r.enabled as i64, r.created_at, r.updated_at],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn row_to_routine(r: &rusqlite::Row) -> rusqlite::Result<Routine> {
        let steps_json: String = r.get(4)?;
        Ok(Routine {
            id: r.get(0)?, name: r.get(1)?, prompt: r.get(2)?, target_app: r.get(3)?,
            steps: serde_json::from_str(&steps_json).unwrap_or_default(),
            enabled: r.get::<_, i64>(5)? != 0, created_at: r.get(6)?, updated_at: r.get(7)?,
        })
    }

    pub fn list_routines(&self) -> Vec<Routine> {
        let c = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Ok(mut st) = c.prepare("SELECT id,name,prompt,target_app,steps_json,enabled,created_at,updated_at FROM routines ORDER BY updated_at DESC") {
            if let Ok(rows) = st.query_map([], Self::row_to_routine) { out.extend(rows.filter_map(|r| r.ok())); }
        }
        out
    }

    pub fn get_routine(&self, id: &str) -> Option<Routine> {
        let c = self.conn.lock().unwrap();
        c.query_row("SELECT id,name,prompt,target_app,steps_json,enabled,created_at,updated_at FROM routines WHERE id=?1", params![id], Self::row_to_routine).optional().ok().flatten()
    }

    pub fn find_routine_by_name(&self, name: &str) -> Option<Routine> {
        let key = name.trim();
        self.list_routines().into_iter().filter(|r| r.name.trim().eq_ignore_ascii_case(key)).max_by_key(|r| r.enabled)
    }

    pub fn delete_routine(&self, id: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute("DELETE FROM routines WHERE id=?1", params![id]).map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---------- app notes ----------
    pub fn list_notes(&self) -> Vec<AppNote> {
        let c = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Ok(mut st) = c.prepare("SELECT app_key,app_name,content,position FROM app_notes ORDER BY app_key, position, id") {
            if let Ok(rows) = st.query_map([], |r| Ok(AppNote { app_key: r.get(0)?, app_name: r.get(1)?, content: r.get(2)?, position: r.get(3)? })) {
                out.extend(rows.filter_map(|r| r.ok()));
            }
        }
        out
    }

    /// Adds a note enforcing Freefall's limits: at most 10 apps and 5 notes per app.
    pub fn add_note(&self, app_key: &str, app_name: &str, content: &str) -> Result<AppNote, String> {
        let app_key = app_key.trim();
        let content = content.trim();
        if app_key.is_empty() { return Err("需要指定应用".into()); }
        if content.is_empty() { return Err("笔记内容不能为空".into()); }
        if content.chars().count() > 200 { return Err("每条笔记最多 200 个字".into()); }
        let existing = self.list_notes();
        let apps: std::collections::BTreeSet<&str> = existing.iter().map(|n| n.app_key.as_str()).collect();
        let for_app = existing.iter().filter(|n| n.app_key == app_key).count();
        if for_app >= 5 { return Err(format!("「{app_name}」已经有 5 条笔记，达到上限；请先删除一条")); }
        if for_app == 0 && apps.len() >= 10 { return Err("最多为 10 个应用保存专属笔记，请先删除某个应用的笔记".into()); }
        if existing.iter().any(|n| n.app_key == app_key && n.content == content) { return Err("这条笔记已经存在".into()); }
        let pos = existing.iter().filter(|n| n.app_key == app_key).map(|n| n.position).max().map(|p| p + 1).unwrap_or(0);
        let c = self.conn.lock().unwrap();
        c.execute("INSERT INTO app_notes (app_key,app_name,content,position) VALUES (?1,?2,?3,?4)", params![app_key, app_name, content, pos]).map_err(|e| e.to_string())?;
        Ok(AppNote { app_key: app_key.to_string(), app_name: app_name.to_string(), content: content.to_string(), position: pos })
    }

    pub fn delete_note(&self, app_key: &str, content: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute("DELETE FROM app_notes WHERE app_key=?1 AND content=?2", params![app_key, content]).map_err(|e| e.to_string())?;
        Ok(())
    }

    // ---------- memories ----------
    pub fn list_memories(&self) -> Vec<MemoryItem> {
        let c = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Ok(mut st) = c.prepare("SELECT id,content,created_at FROM memories ORDER BY created_at DESC, id DESC") {
            if let Ok(rows) = st.query_map([], |r| Ok(MemoryItem { id: r.get(0)?, content: r.get(1)?, created_at: r.get(2)? })) {
                out.extend(rows.filter_map(|r| r.ok()));
            }
        }
        out
    }

    pub fn add_memory(&self, content: &str, created_at: i64) -> Result<MemoryItem, String> {
        let content = content.trim();
        if content.is_empty() { return Err("记忆内容不能为空".into()); }
        if content.chars().count() > 300 { return Err("单条记忆最多 300 个字".into()); }
        let c = self.conn.lock().unwrap();
        c.execute("INSERT INTO memories (content,created_at) VALUES (?1,?2)", params![content, created_at]).map_err(|e| e.to_string())?;
        Ok(MemoryItem { id: c.last_insert_rowid(), content: content.to_string(), created_at })
    }

    pub fn delete_memory(&self, id: i64) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute("DELETE FROM memories WHERE id=?1", params![id]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_memories(&self) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute("DELETE FROM memories", []).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Writes a consistent snapshot of the database to `path` (used by data export).
    pub fn backup_to(&self, path: &Path) -> Result<(), String> {
        if path.exists() { std::fs::remove_file(path).map_err(|e| e.to_string())?; }
        let c = self.conn.lock().unwrap();
        c.execute("VACUUM INTO ?1", params![path.to_string_lossy().to_string()]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Removes every task, step, routine, note and memory ("delete all data").
    pub fn clear_all(&self) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute_batch("DELETE FROM steps; DELETE FROM tasks; DELETE FROM routines; DELETE FROM app_notes; DELETE FROM memories;").map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RoutineStep;

    fn store() -> Store { Store::open(Path::new(":memory:")).unwrap() }

    fn sample_task(id: &str, title: &str) -> Task {
        Task { id: id.into(), title: title.into(), prompt: title.into(), mode: Mode::Background, source: "text".into(), target_app: Some("微信".into()), status: TaskStatus::Running, created_at: 1000, ..Default::default() }
    }

    #[test]
    fn tasks_steps_roundtrip_search_and_delete() {
        let s = store();
        s.create_task(&sample_task("t1", "给张三发消息")).unwrap();
        s.create_task(&sample_task("t2", "打开B站")).unwrap();
        let mut step = StepRecord { task_id: "t1".into(), idx: 1, kind: StepKind::Command, text: "click 10 20".into(), status: StepStatus::Running, started_at: Some(1001), ..Default::default() };
        s.add_step(&mut step).unwrap();
        assert!(step.id > 0);
        step.status = StepStatus::Done; step.duration_ms = Some(42); step.observed_via = Some("dry-run".into());
        s.update_step(&step).unwrap();
        s.finish_task("t1", TaskStatus::Done, "已发送", 1500).unwrap();
        let t = s.get_task("t1").unwrap();
        assert_eq!(t.status, TaskStatus::Done);
        assert_eq!(t.duration_ms, Some(500));
        assert_eq!(t.steps.len(), 1);
        assert_eq!(t.steps[0].status, StepStatus::Done);
        assert_eq!(t.steps[0].observed_via.as_deref(), Some("dry-run"));
        assert_eq!(s.list_tasks(Some("B站")).len(), 1);
        assert_eq!(s.list_tasks(Some("张三")).len(), 1);
        assert_eq!(s.list_tasks(Some("不存在")).len(), 0);
        assert_eq!(s.list_tasks(None).len(), 2);
        s.delete_task("t1").unwrap();
        assert!(s.get_task("t1").is_none());
    }

    #[test]
    fn routines_crud_and_lookup_prefers_enabled() {
        let s = store();
        let r = Routine { id: "r1".into(), name: "每日签到".into(), prompt: "打开B站签到".into(), target_app: None, steps: vec![RoutineStep::ClickLabel { label: "签到".into() }, RoutineStep::Plan { hint: "继续".into() }], enabled: true, created_at: 1, updated_at: 1 };
        s.upsert_routine(&r).unwrap();
        assert_eq!(s.list_routines().len(), 1);
        assert_eq!(s.find_routine_by_name("每日签到").unwrap().steps.len(), 2);
        let mut r2 = r.clone(); r2.enabled = false; r2.updated_at = 2;
        s.upsert_routine(&r2).unwrap();
        assert!(!s.find_routine_by_name("每日签到").unwrap().enabled);
        s.delete_routine("r1").unwrap();
        assert!(s.get_routine("r1").is_none());
    }

    #[test]
    fn notes_enforce_limits_and_dedupe() {
        let s = store();
        for app in 0..10 {
            for n in 0..5 {
                s.add_note(&format!("app{app}"), &format!("应用{app}"), &format!("笔记{n}")).unwrap();
            }
        }
        assert!(s.add_note("app0", "应用0", "第六条").is_err());
        assert!(s.add_note("app10", "应用10", "第十一个应用").is_err());
        assert!(s.add_note("app0", "应用0", "笔记0").is_err());
        assert_eq!(s.list_notes().len(), 50);
        s.delete_note("app0", "笔记0").unwrap();
        assert!(s.add_note("app0", "应用0", "新笔记").is_ok());
        assert!(s.add_note("app1", "应用1", &"长".repeat(201)).is_err());
    }

    #[test]
    fn memories_crud() {
        let s = store();
        let m = s.add_memory("用户常用微信联系同事", 5).unwrap();
        assert_eq!(s.list_memories().len(), 1);
        s.delete_memory(m.id).unwrap();
        assert!(s.list_memories().is_empty());
        s.add_memory("a", 1).unwrap();
        s.clear_memories().unwrap();
        assert!(s.list_memories().is_empty());
        assert!(s.add_memory("  ", 1).is_err());
    }
}
