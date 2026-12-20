use crate::commands::Command;
use crate::core::{ActiveTask, CoreInner};
use crate::grounding::locate_local;
use crate::orchestrator::{add_step, build_env, capture_turn, execute_line, finish_step, run_task_inner, TaskOutcome, TurnEnv};
use crate::types::{MouseButton, Routine, RoutineStep, StepKind, StepStatus, TaskStatus};
use std::sync::{Arc, Mutex};

fn bracketed(s: &str) -> Option<String> {
    let a = s.find('「')?;
    let rest = &s[a + 3..];
    let b = rest.find('」')?;
    Some(rest[..b].to_string())
}

fn between(s: &str, start: &str, end: &str) -> Option<String> {
    let a = s.find(start)? + start.len();
    let rest = &s[a..];
    let b = rest.find(end)?;
    Some(rest[..b].to_string())
}

fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n") }

/// Extract a reviewable routine draft from a successful task. Coordinates, typed field values
/// (other than what should be typed into a field) and raw typing/click commands stay out.
pub fn draft_steps(prompt: &str, steps: &[crate::types::StepRecord]) -> Vec<RoutineStep> {
    let mut out: Vec<RoutineStep> = Vec::new();
    for s in steps {
        if s.kind != StepKind::Command || s.status != StepStatus::Done { continue; }
        let text = s.text.as_str();
        let detail = s.detail.as_deref().unwrap_or("");
        if let Some(rest) = text.strip_prefix("按键 ") {
            let keys: Vec<String> = rest.split('+').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
            if !keys.is_empty() && !keys.iter().any(|k| k == "enter" || k == "return") {
                out.push(RoutineStep::PressKey { keys });
            } else if keys == ["enter"] {
                // Enter usually means "send/submit" — leave it to the planner unless it was just search.
                if prompt.contains("搜索") { out.push(RoutineStep::PressKey { keys }); }
            }
        } else if let Some(target) = text.strip_prefix("打开「").and_then(|r| r.strip_suffix('」')) {
            out.push(RoutineStep::Open { target: target.to_string() });
        } else if text.starts_with("输入「") {
            if let Some(t) = between(text, "输入「", "」") { out.push(RoutineStep::TypeInto { role: None, label: None, text: t }); }
        } else if text.starts_with("在元素 #") && text.contains("输入「") {
            if let Some(t) = between(text, "输入「", "」") {
                out.push(RoutineStep::TypeInto { role: None, label: bracketed(detail), text: t });
            }
        } else if text.starts_with("点击") || text.starts_with("左键点击") || text.starts_with("右键点击") || text.starts_with("双击") {
            if let Some(label) = bracketed(detail) {
                if !label.is_empty() { out.push(RoutineStep::ClickLabel { label }); }
            }
        }
    }
    // Compress runs of plain typing into the preceding click target as a labelled TypeInto.
    let mut merged: Vec<RoutineStep> = Vec::new();
    for st in out {
        if let RoutineStep::TypeInto { role: None, label: None, text } = &st {
            if let Some(RoutineStep::ClickLabel { label }) = merged.last() {
                let l = label.clone();
                merged.pop();
                merged.push(RoutineStep::TypeInto { role: None, label: Some(l), text: text.clone() });
                continue;
            }
        }
        merged.push(st);
    }
    if merged.is_empty() {
        merged.push(RoutineStep::Plan { hint: "按原请求重新完成".into() });
    }
    merged
}

/// Save a successful task as a named routine for review.
pub fn save_routine_from_task(core: &CoreInner, task_id: &str, name: &str) -> Result<Routine, String> {
    let name = name.trim();
    if name.is_empty() { return Err("请为例程起一个名字，例如「每日签到」。".into()); }
    if name.chars().count() > 20 { return Err("例程名称最多 20 个字。".into()); }
    let mut task = core.store.get_task(task_id).ok_or_else(|| "找不到这个任务。".to_string())?;
    if task.status != TaskStatus::Done { return Err("只有成功完成的任务才能存为例程。".into()); }
    if core.store.find_routine_by_name(name).is_some() { return Err(format!("已经有名为「{name}」的例程了，请换一个名字。")); }
    let steps = draft_steps(&task.prompt, &task.steps);
    let now = chrono::Utc::now().timestamp_millis();
    let routine = Routine {
        id: format!("r-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
        name: name.to_string(),
        prompt: task.prompt.clone(),
        target_app: task.target_app.clone(),
        steps,
        enabled: true,
        created_at: now,
        updated_at: now,
    };
    core.store.upsert_routine(&routine)?;
    task.routine_saved = true;
    core.store.update_task(&task)?;
    Ok(routine)
}

pub fn describe_steps(steps: &[RoutineStep]) -> String {
    if steps.is_empty() { return "（无步骤，按原请求重新规划）".into(); }
    steps.iter().enumerate().map(|(i, s)| match s {
        RoutineStep::ClickLabel { label } => format!("{}. 点击「{}」", i + 1, label),
        RoutineStep::TypeInto { role, label, text } => {
            let target = label.clone().or_else(|| role.clone()).unwrap_or_else(|| "当前输入框".into());
            format!("{}. 在「{}」输入「{}」", i + 1, target, text.chars().take(24).collect::<String>())
        }
        RoutineStep::PressKey { keys } => format!("{}. 按键 {}", i + 1, keys.join("+")),
        RoutineStep::Open { target } => format!("{}. 打开「{}」", i + 1, target),
        RoutineStep::Plan { hint } => format!("{}. 交给规划（{}）", i + 1, hint),
    }).collect::<Vec<_>>().join("\n")
}

async fn continue_with_planner(
    core: &Arc<CoreInner>, active: &ActiveTask, routine: &Routine, progress: &[String], reason: &str, remaining: &[RoutineStep], step_idx: i32,
    held_keys: &Arc<Mutex<Vec<String>>>, held_mouse: &Arc<Mutex<Vec<MouseButton>>>,
) -> Result<TaskOutcome, String> {
    let done_txt = if progress.is_empty() { "（还没有自动完成任何步骤）".to_string() } else { progress.join("\n") };
    let instruction = format!(
        "这是一次例程运行：例程「{}」来自之前成功完成的任务「{}」。\n已自动完成：\n{}\n接下来需要你继续（{}）。剩余步骤提纲：\n{}\n请以最新截图为准完成原任务「{}」；如果界面已经变化，请自行调整思路，不要重复失败的步骤。",
        routine.name, routine.prompt, done_txt, reason, describe_steps(remaining), routine.prompt,
    );
    Box::pin(run_task_inner(core, active, held_keys, held_mouse, Some(instruction), Some(step_idx))).await
}

/// Run a saved routine by name. Replayable steps run locally through the same safety gate and mode;
/// any step that cannot be resolved is handed back to the planner with the original request and progress.
pub(crate) async fn run_named_routine(
    core: &Arc<CoreInner>,
    active: &ActiveTask,
    name: &str,
    held_keys: &Arc<Mutex<Vec<String>>>,
    held_mouse: &Arc<Mutex<Vec<MouseButton>>>,
    step_idx: i32,
) -> Result<TaskOutcome, String> {
    let Some(routine) = core.store.find_routine_by_name(name) else {
        return Ok(TaskOutcome::failed(format!("没有找到名为「{name}」的例程。可以到「例程」页查看已保存的例程。")));
    };
    if !routine.enabled {
        return Ok(TaskOutcome::failed(format!("例程「{name}」已停用，请先在「例程」页启用它。")));
    }
    let mut idx = step_idx;
    let mut s = add_step(core, &active.task_id, { idx += 1; idx }, StepKind::Plan, format!("开始运行例程「{}」", routine.name), Some(format!("共 {} 步", routine.steps.len())), StepStatus::Running);
    finish_step(core, &mut s, StepStatus::Done, None, Some("noop".into()));
    let mut progress: Vec<String> = Vec::new();
    let mut subtasks = Vec::new();

    for (i, step) in routine.steps.iter().enumerate() {
        if active.cancel.is_cancelled() { return Ok(TaskOutcome::stopped("已停止")); }
        let remaining = &routine.steps[i..];
        let line: String = match step {
            RoutineStep::Plan { hint } => {
                return continue_with_planner(core, active, &routine, &progress, &format!("第 {} 步交给规划：{}", i + 1, hint), remaining, idx, held_keys, held_mouse).await;
            }
            RoutineStep::Open { target } => format!("open \"{}\"", esc(target)),
            RoutineStep::PressKey { keys } => format!("press {}", keys.join("+")),
            RoutineStep::ClickLabel { label } => {
                let frame = match capture_turn(core, active) { Ok(f) => f, Err(_) => return continue_with_planner(core, active, &routine, &progress, "无法获取当前屏幕画面", remaining, idx, held_keys, held_mouse).await };
                let env = build_env(core, active, &frame);
                match locate_local(label, &env.elements, &env.ocr) {
                    Some(loc) if loc.via == "ax" => {
                        let el = env.elements.iter().find(|e| e.label == loc.label && !e.secure && e.frame.map(|f| (f[0] + f[2] / 2.0 - loc.x).abs() < 2.0 && (f[1] + f[3] / 2.0 - loc.y).abs() < 2.0).unwrap_or(false))
                            .or_else(|| env.elements.iter().find(|e| e.label == loc.label && !e.secure));
                        match el { Some(e) => format!("press #{}", e.index), None => format!("click {:.0} {:.0}", loc.x, loc.y) }
                    }
                    Some(loc) => format!("click {:.0} {:.0}", loc.x, loc.y),
                    None => return continue_with_planner(core, active, &routine, &progress, &format!("在界面上没有找到「{label}」"), remaining, idx, held_keys, held_mouse).await,
                }
            }
            RoutineStep::TypeInto { role, label, text } => {
                if label.is_some() || role.is_some() {
                    let frame = match capture_turn(core, active) { Ok(f) => f, Err(_) => return continue_with_planner(core, active, &routine, &progress, "无法获取当前屏幕画面", remaining, idx, held_keys, held_mouse).await };
                    let env = build_env(core, active, &frame);
                    let want_label = label.clone().unwrap_or_default();
                    let want_role = role.clone().unwrap_or_default();
                    let el = env.elements.iter().find(|e| !e.secure && (want_label.is_empty() || e.label.contains(&want_label)) && (want_role.is_empty() || e.role.contains(&want_role)));
                    match el {
                        Some(e) => format!("type #{} \"{}\"", e.index, esc(text)),
                        None => return continue_with_planner(core, active, &routine, &progress, &format!("没有找到输入框「{}」", want_label), remaining, idx, held_keys, held_mouse).await,
                    }
                } else {
                    format!("type \"{}\"", esc(text))
                }
            }
        };
        let env = match capture_turn(core, active) { Ok(f) => build_env(core, active, &f), Err(_) => TurnEnv::default() };
        let (flow, hist) = execute_line(core, active, &env, held_keys, held_mouse, &mut subtasks, &mut idx, &line, active.setup.norm1000).await;
        match flow {
            crate::orchestrator::LineFlow::Fatal(status, summary) => return Ok(TaskOutcome { status, summary }),
            crate::orchestrator::LineFlow::Done(summary) => return Ok(TaskOutcome::done(summary)),
            crate::orchestrator::LineFlow::Continue => {}
        }
        let result = hist.map(|h| h.result).unwrap_or_default();
        if result.starts_with("失败") || result.starts_with("未找到") || result.starts_with("已拒绝") {
            return continue_with_planner(core, active, &routine, &progress, &format!("第 {} 步没有成功：{}", i + 1, result), &routine.steps[i + 1..], idx, held_keys, held_mouse).await;
        }
        progress.push(format!("第 {} 步已完成（{}）", i + 1, routine.steps[i].clone().summary_hint()));
        if active.cancel.is_cancelled() { return Ok(TaskOutcome::stopped("已停止")); }
    }
    // If the last step was just a search or typing, let the user see the result.
    let _ = idx;
    Ok(TaskOutcome::done(format!("例程「{}」已运行完成。", routine.name)))
}

impl RoutineStep {
    fn summary_hint(&self) -> String {
        match self {
            RoutineStep::ClickLabel { label } => format!("点击「{label}」"),
            RoutineStep::TypeInto { text, .. } => format!("输入 {} 个字", text.chars().count()),
            RoutineStep::PressKey { keys } => format!("按键 {}", keys.join("+")),
            RoutineStep::Open { target } => format!("打开「{target}」"),
            RoutineStep::Plan { .. } => "交给规划".into(),
        }
    }
}

#[allow(dead_code)]
fn _unused(_: &Command) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_support::*;
    use crate::types::Mode;
    use std::time::Duration;

    fn routine(id: &str, name: &str, steps: Vec<RoutineStep>) -> Routine {
        let now = chrono::Utc::now().timestamp_millis();
        Routine { id: id.into(), name: name.into(), prompt: "打开文件传输助手".into(), target_app: Some("微信".into()), steps, enabled: true, created_at: now, updated_at: now }
    }

    #[tokio::test]
    async fn replay_clicks_element_by_label_without_calling_model() {
        let backend = ScriptedBackend::new(vec![vec!["done \"不应该调用模型\"".into()]]);
        let (core, platform, store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        store.upsert_routine(&routine("r1", "打开文件传输助手", vec![RoutineStep::ClickLabel { label: "文件传输助手".into() }])).unwrap();
        let mut rx = core.subscribe();
        let task = core.submit_task("运行例程 打开文件传输助手", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done, "{summary}");
        assert!(summary.contains("已运行完成"), "{summary}");
        assert!(platform.calls().iter().any(|c| c == "ax_press:微信:#2:文件传输助手"), "{:?}", platform.calls());
        assert!(backend.requests().is_empty(), "replayable routine must not call the model");
    }

    #[tokio::test]
    async fn unresolved_routine_step_hands_back_to_planner_with_progress() {
        let backend = ScriptedBackend::new(vec![vec!["done \"已由规划完成\"".into()]]);
        let (core, _platform, store, _dir) = test_core_with(Mode::Background, backend.clone(), |_| {});
        store.upsert_routine(&routine("r2", "每日签到", vec![RoutineStep::Plan { hint: "按原请求重新规划".into() }])).unwrap();
        let mut rx = core.subscribe();
        let task = core.submit_task("运行例程 每日签到", "text").unwrap();
        let (status, summary) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        assert_eq!(summary, "已由规划完成");
        let reqs = backend.requests();
        assert_eq!(reqs.len(), 1);
        assert!(reqs[0].user_text.contains("这是一次例程运行"), "{}", reqs[0].user_text);
        assert!(reqs[0].user_text.contains("每日签到"));
    }

    #[tokio::test]
    async fn unknown_or_disabled_routine_fails_with_actionable_chinese_message() {
        let (core, _platform, store, _dir) = test_core_with(Mode::Background, ScriptedBackend::new(vec![]), |_| {});
        let mut disabled = routine("r3", "停用的例程", vec![RoutineStep::Plan { hint: "x".into() }]);
        disabled.enabled = false;
        store.upsert_routine(&disabled).unwrap();
        for (prompt, expect) in [("运行例程 不存在的例程", "没有找到"), ("运行例程 停用的例程", "已停用")] {
            let mut rx = core.subscribe();
            let task = core.submit_task(prompt, "text").unwrap();
            let (status, summary) = wait_task_finished(&mut rx, &task.id, 2000).await.unwrap();
            assert_eq!(status, TaskStatus::Failed);
            assert!(summary.contains(expect), "{summary}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test]
    async fn save_routine_from_completed_task_extracts_labels_without_coordinates() {
        let backend = ScriptedBackend::new(vec![vec!["press #2".into(), "done \"已打开文件传输助手\"".into()]]);
        let (core, _platform, _store, _dir) = test_core_with(Mode::DryRun, backend, |_| {});
        let mut rx = core.subscribe();
        let task = core.submit_task("打开文件传输助手", "text").unwrap();
        // "打开文件传输助手" is an instant open? It is not a known app, so it goes to the planner.
        let (status, _) = wait_task_finished(&mut rx, &task.id, 3000).await.unwrap();
        assert_eq!(status, TaskStatus::Done);
        let r = save_routine_from_task(&core, &task.id, "打开文件传输助手").unwrap();
        assert_eq!(r.name, "打开文件传输助手");
        assert!(r.steps.contains(&RoutineStep::ClickLabel { label: "文件传输助手".into() }), "{:?}", r.steps);
        assert!(!format!("{:?}", r.steps).contains("点击元素 #2"), "no element numbers in routines");
        let again = save_routine_from_task(&core, &task.id, "打开文件传输助手").unwrap_err();
        assert!(again.contains("同名") || again.contains("已经有"), "{again}");
    }
}
