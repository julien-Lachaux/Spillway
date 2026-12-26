//! Progress lines of a long command. In JSON mode they are event lines on stdout, else
//! messages on stderr. A caller that stops reading must not stop the command: the lines are
//! written by another thread, and dropped when it cannot keep up.

use std::io::Write;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::thread::JoinHandle;

use spillway_common::envelope::Event;
use spillway_engine::clean_text;

const QUEUE: usize = 1024;
const MAX_EVENT_CHARS: usize = 2000;

pub struct Events {
    json: bool,
    sender: Option<SyncSender<String>>,
    writer: Option<JoinHandle<()>>,
}

impl Events {
    pub fn new(json: bool) -> Self {
        let (sender, lines) = sync_channel::<String>(QUEUE);
        let writer = std::thread::spawn(move || {
            for line in lines {
                // A closed pipe is not a reason to stop: the outcome is stored.
                let _ = if json {
                    let mut out = std::io::stdout().lock();
                    writeln!(out, "{line}").and_then(|()| out.flush())
                } else {
                    writeln!(std::io::stderr(), "spillway-env: {line}")
                };
            }
        });
        Self {
            json,
            sender: Some(sender),
            writer: Some(writer),
        }
    }

    pub fn step(&self, step: &str, message: &str) {
        self.send(Event::Step {
            step: step.into(),
            message: clean_text(message, MAX_EVENT_CHARS),
        });
    }

    pub fn output(&self, stream: &str, line: &str) {
        self.send(Event::Output {
            stream: stream.into(),
            line: clean_text(line, MAX_EVENT_CHARS),
        });
    }

    pub fn warning(&self, code: &str, message: &str) {
        self.send(Event::Warning {
            code: code.into(),
            message: clean_text(message, MAX_EVENT_CHARS),
        });
    }

    fn send(&self, event: Event) {
        let line = if self.json {
            serde_json::to_string(&event).ok()
        } else {
            Some(match event {
                Event::Step { message, .. } => message,
                Event::Output { stream, line } => format!("{stream}: {line}"),
                Event::Warning { code, message } => format!("warning: {code}: {message}"),
                Event::Unrecognised => return,
            })
        };
        if let (Some(line), Some(sender)) = (line, &self.sender) {
            let _ = sender.try_send(line);
        }
    }
}

/// Every event is written before the result line.
impl Drop for Events {
    fn drop(&mut self) {
        drop(self.sender.take());
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}
