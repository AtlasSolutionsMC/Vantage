use std::fmt;
use tracing::{Event, Subscriber};
use tracing_subscriber::{
    fmt::{FmtContext, FormatEvent, FormatFields, format::Writer, time::FormatTime},
    registry::LookupSpan,
};

pub(crate) struct ConsoleFormat<T> {
    pub timer: Option<T>,
    pub threads: bool,
    pub thread_ids: bool,
    pub target: bool,
}

impl<S, N, T> FormatEvent<S, N> for ConsoleFormat<T>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
    T: FormatTime,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut out: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        out.write_char('[')?;
        if let Some(timer) = &self.timer {
            timer.format_time(&mut out)?;
            out.write_char(' ')?;
        }
        if self.threads || self.thread_ids {
            let thread = std::thread::current();
            if self.threads {
                write!(out, "{}/", thread.name().unwrap_or("unnamed"))?;
            }
            if self.thread_ids {
                write!(out, "{:?}/", thread.id())?;
            }
        }
        let level = *meta.level();
        if out.has_ansi_escapes() {
            let color = match level {
                tracing::Level::ERROR => 31,
                tracing::Level::WARN => 33,
                tracing::Level::INFO => 32,
                tracing::Level::DEBUG => 36,
                tracing::Level::TRACE => 90,
            };
            write!(out, "\x1b[{color}m{level}\x1b[0m")?;
        } else {
            write!(out, "{level}")?;
        }
        out.write_str("]: ")?;
        if self.target {
            write!(out, "[{}] ", meta.target())?;
        }
        ctx.format_fields(out.by_ref(), event)?;
        writeln!(out)
    }
}

pub(crate) fn strip_terminal_codes(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\x1b') {
        return text.into();
    }
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            clean.push(ch);
            continue;
        }
        match chars.next() {
            Some('[') => {
                chars.find(|c| ('@'..='~').contains(c));
            }
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && chars.next() == Some('\\')) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    clean.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek};

    #[test]
    fn terminal_codes_leave_link_text_and_unicode_intact() {
        let linked = "\x1b]8;;https://example.org\x1b\\\x1b[32mทดสอบ\x1b[0m\x1b]8;;\x1b\\";
        assert_eq!(strip_terminal_codes(linked), "ทดสอบ");
        assert_eq!(strip_terminal_codes("a\x1b[2Kb"), "ab");
    }

    #[test]
    fn plain_console_supports_custom_time_and_optional_target() {
        struct Clock;
        impl FormatTime for Clock {
            fn format_time(&self, out: &mut Writer<'_>) -> fmt::Result {
                out.write_str("12:34:56")
            }
        }
        for (timed, expected) in [
            (true, "[12:34:56 INFO]: Ready\n"),
            (false, "[INFO]: [server] Ready\n"),
        ] {
            let output = std::sync::Arc::new(tempfile::tempfile().unwrap());
            let subscriber = tracing_subscriber::fmt()
                .with_ansi(false)
                .event_format(ConsoleFormat {
                    timer: timed.then_some(Clock),
                    threads: false,
                    thread_ids: false,
                    target: !timed,
                })
                .with_writer(output.clone())
                .finish();
            tracing::subscriber::with_default(
                subscriber,
                || tracing::info!(target: "server", "Ready"),
            );
            let mut actual = String::new();
            output.as_ref().rewind().unwrap();
            output.as_ref().read_to_string(&mut actual).unwrap();
            assert_eq!(actual, expected);
        }
    }
}
