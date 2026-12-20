use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClockEntry {
    pub task: String,
    pub kind: String,
    pub ms: i64,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub detail: String,
}

/// Append-only local JSONL timing log (one file per task under `<data>/logs/runs/`).
#[derive(Debug, Clone)]
pub struct ClockLog {
    pub dir: PathBuf,
}

impl ClockLog {
    pub fn new(dir: PathBuf) -> Self { Self { dir } }
    pub fn file_for(&self, task_id: &str) -> PathBuf { self.dir.join(format!("{task_id}.jsonl")) }

    pub fn append(&self, task_id: &str, kind: &str, ms: i64, detail: &str) {
        let _ = std::fs::create_dir_all(&self.dir);
        let entry = ClockEntry { task: task_id.to_string(), kind: kind.to_string(), ms, at: chrono::Utc::now().timestamp_millis(), detail: detail.chars().take(120).collect() };
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.file_for(task_id)) {
            if let Ok(line) = serde_json::to_string(&entry) { let _ = writeln!(f, "{line}"); }
        }
    }
}

pub fn read_entries(path: &Path) -> Vec<ClockEntry> {
    let Ok(text) = std::fs::read_to_string(path) else { return vec![] };
    text.lines().filter_map(|l| serde_json::from_str::<ClockEntry>(l).ok()).collect()
}

/// Find the log file for a task id, or the most recently modified log in the directory.
pub fn resolve_log_path(dir_or_file: &Path, which: Option<&str>) -> Option<PathBuf> {
    if dir_or_file.is_file() { return Some(dir_or_file.to_path_buf()); }
    if let Some(id) = which {
        if id != "latest" {
            let p = dir_or_file.join(format!("{id}.jsonl"));
            if p.exists() { return Some(p); }
        }
    }
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir_or_file).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map(|x| x == "jsonl").unwrap_or(false)).filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().next().map(|(_, p)| p)
}

/// Render one of Freefall's six clocks (observe, dispatch, inference, safety, execute, feedback)
/// as a plain-text table. Any other kinds (e.g. total) are included too.
pub fn render_replay(entries: &[ClockEntry]) -> String {
    if entries.is_empty() { return "没有可回放的计时记录。".into(); }
    let task = entries.last().map(|e| e.task.clone()).unwrap_or_default();
    let mut out = format!("任务 {task} 的计时（毫秒）\n{:<14}{:>6}{:>10}{:>10}{:>10}\n", "阶段", "次数", "合计", "平均", "最大");
    let kinds = ["observe", "dispatch", "first_token", "inference", "safety", "execute", "feedback", "total"];
    let mut seen: Vec<String> = Vec::new();
    let mut all_kinds: Vec<String> = kinds.iter().map(|s| s.to_string()).collect();
    all_kinds.extend(entries.iter().map(|e| e.kind.clone()));
    for k in &all_kinds {
        if seen.contains(k) { continue; }
        seen.push(k.clone());
        let vals: Vec<i64> = entries.iter().filter(|e| e.kind == *k).map(|e| e.ms).collect();
        if vals.is_empty() { continue; }
        let sum: i64 = vals.iter().sum();
        let max = *vals.iter().max().unwrap_or(&0);
        out.push_str(&format!("{:<14}{:>6}{:>10}{:>10}{:>10}\n", k, vals.len(), sum, sum / vals.len() as i64, max));
    }
    out.push_str("\n说明：observe=取画面，dispatch=安全闸门+排队，first_token=模型首个字，inference=整轮规划，safety=风险判定，execute=执行动作，feedback=等待反馈。\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_log_roundtrip_and_replay_table() {
        let dir = std::env::temp_dir().join(format!("qingluo-clock-{}", uuid::Uuid::new_v4()));
        let log = ClockLog::new(dir.clone());
        log.append("t1", "observe", 120, "capture");
        log.append("t1", "observe", 80, "capture");
        log.append("t1", "execute", 35, "click");
        log.append("t1", "total", 900, "");
        let path = resolve_log_path(&dir, Some("t1")).unwrap();
        let entries = read_entries(&path);
        assert_eq!(entries.len(), 4);
        let table = render_replay(&entries);
        assert!(table.contains("observe"));
        assert!(table.contains("100"));
        assert!(table.contains("200"));
        assert!(table.contains("total"));
        assert_eq!(resolve_log_path(&dir, Some("nope")).unwrap(), path);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
