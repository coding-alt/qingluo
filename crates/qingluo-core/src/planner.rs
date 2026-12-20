use crate::commands::{clean_line, is_command_line};
use crate::providers::{ChatBackend, ChatRequest, ProviderError, StreamEvent};
use std::sync::Arc;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::task::JoinHandle;

/// Accumulates streamed model deltas and yields command lines the moment each line is complete.
#[derive(Debug, Default)]
pub struct LineStream {
    buf: String,
    /// Characters in completed lines that were dropped because they were not executable commands.
    /// The orchestrator uses this to abort long prose/analysis monologues early.
    pub dropped_chars: usize,
}

impl LineStream {
    pub fn new() -> Self { Self::default() }

    pub fn push(&mut self, delta: &str, out: &mut Vec<String>) {
        self.buf.push_str(delta);
        while let Some(pos) = self.buf.find('\n') {
            let line: String = self.buf.drain(..=pos).collect();
            let cleaned = clean_line(&line);
            if is_command_line(&cleaned) {
                out.push(cleaned);
            } else {
                self.dropped_chars += cleaned.chars().count();
            }
        }
    }

    pub fn finish(&mut self, out: &mut Vec<String>) {
        let rest = std::mem::take(&mut self.buf);
        let cleaned = clean_line(&rest);
        if is_command_line(&cleaned) {
            out.push(cleaned);
        }
    }
}

/// Start streaming one planner turn. The caller consumes `UnboundedReceiver<StreamEvent>` while
/// the returned task feeds it.
pub fn stream_turn(backend: Arc<dyn ChatBackend>, req: ChatRequest) -> (UnboundedReceiver<StreamEvent>, JoinHandle<Result<(), ProviderError>>) {
    let (tx, rx) = unbounded_channel();
    let handle = tokio::spawn(async move { backend.stream_chat(req, tx).await });
    (rx, handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::demo::DemoProvider;

    #[test]
    fn line_stream_emits_lines_before_stream_ends() {
        let mut ls = LineStream::new();
        let mut out = Vec::new();
        ls.push("move 10 20\ncli", &mut out);
        assert_eq!(out, vec!["move 10 20"]);
        ls.push("ck 30 40\nsay \"稍等", &mut out);
        assert_eq!(out, vec!["move 10 20", "click 30 40"]);
        ls.push("一下\"\n```\ntype \"你好\"", &mut out);
        assert_eq!(out, vec!["move 10 20", "click 30 40", "say \"稍等一下\""]);
        ls.finish(&mut out);
        assert_eq!(out.last().unwrap(), "type \"你好\"");
    }

    #[test]
    fn line_stream_ignores_prose_and_numbering() {
        let mut ls = LineStream::new();
        let mut out = Vec::new();
        ls.push("好的，步骤如下：\n1. open \"微信\"\n2) wait 500\n这是说明\n", &mut out);
        assert_eq!(out, vec!["open \"微信\"", "wait 500"]);
        assert!(ls.dropped_chars >= 8, "non-command prose must be measured so long monologues can be aborted");
    }

    #[tokio::test]
    async fn demo_provider_streams_scripted_commands() {
        let demo = Arc::new(DemoProvider);
        let req = ChatRequest { model: "demo:scripted".into(), user_text: "用户请求：往下滚一屏\n".into(), ..Default::default() };
        let (mut rx, handle) = stream_turn(demo, req);
        let mut text = String::new();
        while let Some(ev) = rx.recv().await {
            match ev { StreamEvent::Delta(d) => text.push_str(&d), StreamEvent::Done => break }
        }
        handle.await.unwrap().unwrap();
        let lines = crate::commands::parse_lines(&text);
        assert_eq!(lines[0], "scroll 640 360 0 576");
        assert_eq!(lines.last().unwrap(), "done \"已向下滚动一屏（演示）\"");
    }
}
