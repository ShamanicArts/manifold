//! The IPC callback and poll run on the same UI thread. A synchronous upload
//! can post all 8192 PCM chunks plus 256 metadata chunks before the next tick.
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Inbox {
    lines: VecDeque<(String, bool)>,
    bytes: usize,
}

impl Inbox {
    pub(super) fn push(&mut self, line: &str, chunk: bool) {
        // Bound memory by wire bytes, allowing two maximum base64 transfers.
        // Reserve room for resource-end so overflow becomes an incomplete
        // transfer error in EditorInbox instead of stranding the JS promise.
        const LIMIT: usize = 64 * 1024 * 1024;
        let cost = line.len() + size_of::<(String, bool)>();
        if self.bytes + cost > LIMIT {
            return;
        }
        if self.bytes + cost > LIMIT - 1024 * 1024 && chunk {
            return;
        }
        self.lines.push_back((line.to_owned(), chunk));
        self.bytes += cost;
    }

    pub(super) fn poll(&mut self) -> Vec<String> {
        // Only chunks are absorbed by the assembler. Keep ordinary messages
        // within the host's per-tick action budget.
        let mut lines = Vec::new();
        let mut commands = 0;
        while lines.len() < 512 && commands < 16 {
            let Some((line, chunk)) = self.lines.pop_front() else {
                break;
            };
            commands += usize::from(!chunk);
            self.bytes -= line.len() + size_of::<(String, bool)>();
            lines.push(line);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_resource_burst_survives_delayed_poll() {
        let mut inbox = Inbox::default();
        inbox.push("resource-start", false);
        let payload = "A".repeat(2732);
        for i in 0..8448 {
            inbox.push(&format!("{i}-{payload}"), true);
        }
        inbox.push("resource-end", false);
        let mut lines = std::iter::from_fn(|| {
            let batch = inbox.poll();
            (!batch.is_empty()).then_some(batch)
        })
        .flatten();
        assert_eq!(lines.next().as_deref(), Some("resource-start"));
        for i in 0..8448 {
            assert_eq!(lines.next().unwrap(), format!("{i}-{payload}"));
        }
        assert_eq!(lines.next().as_deref(), Some("resource-end"));
    }
}
