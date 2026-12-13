#[cfg(windows)]
mod windows_event_log {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    use tracing::{field::Visit, Event, Level, Subscriber};
    use tracing_subscriber::layer::{Context, Layer};

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn report(level: Level, message: &str) {
        use windows_sys::Win32::System::EventLog::{
            DeregisterEventSource, RegisterEventSourceW, ReportEventW, EVENTLOG_ERROR_TYPE,
            EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
        };

        let source = wide("MailBackupService");
        let handle = unsafe { RegisterEventSourceW(std::ptr::null(), source.as_ptr()) };
        if handle.is_null() {
            return;
        }
        let message = wide(message);
        let strings = [message.as_ptr()];
        let event_type = match level {
            Level::ERROR => EVENTLOG_ERROR_TYPE,
            Level::WARN => EVENTLOG_WARNING_TYPE,
            _ => EVENTLOG_INFORMATION_TYPE,
        };
        unsafe {
            ReportEventW(
                handle,
                event_type,
                0,
                1,
                std::ptr::null_mut(),
                1,
                0,
                strings.as_ptr(),
                std::ptr::null(),
            );
            DeregisterEventSource(handle);
        }
    }

    #[derive(Default)]
    struct Fields {
        message: String,
        details: Vec<String>,
    }

    impl Visit for Fields {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "message" {
                self.message.push_str(value);
            } else {
                self.details.push(format!("{}={value}", field.name()));
            }
        }

        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.message.push_str(&format!("{value:?}"));
            } else {
                self.details.push(format!("{}={value:?}", field.name()));
            }
        }
    }

    pub struct EventLogLayer;

    impl<S: Subscriber> Layer<S> for EventLogLayer {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            let mut fields = Fields::default();
            event.record(&mut fields);
            let message = if fields.details.is_empty() {
                fields.message
            } else if fields.message.is_empty() {
                fields.details.join(" ")
            } else {
                format!("{} ({})", fields.message, fields.details.join(" "))
            };
            report(*event.metadata().level(), &message);
        }
    }

    #[cfg(test)]
    pub fn report_test(message: &str) {
        report(tracing::Level::INFO, message);
    }

    pub fn init() {
        use tracing_subscriber::filter::EnvFilter;
        use tracing_subscriber::prelude::*;
        use tracing_subscriber::util::SubscriberInitExt;
        let filter = EnvFilter::new("info,sqlx=warn,hyper=warn,reqwest=warn,rustls=warn");
        let subscriber = tracing_subscriber::registry().with(EventLogLayer.with_filter(filter));
        let _ = subscriber.try_init();
    }
}

#[cfg(windows)]
pub use windows_event_log::init;

#[cfg(not(windows))]
pub fn init() {}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn writes_application_event() {
        super::windows_event_log::report_test("MailBackup service event log test");
    }
}
