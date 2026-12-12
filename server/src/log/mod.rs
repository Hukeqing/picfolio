use crate::common::env::{AppConfig, Environment};
use flexi_logger::filter::{LogLineFilter, LogLineWriter};
use flexi_logger::{Cleanup, Criterion, DeferredNow, Duplicate, FileSpec, Logger, Naming, Record};
use log::{LevelFilter, info};
use std::fs;

pub fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        log::error!("panic: {info}");
        log::logger().flush();
    }));
}

pub fn init_log(config: &AppConfig) {
    let level = if config.env == Environment::Prod {
        "info"
    } else {
        "debug"
    };
    let logger = Logger::try_with_str(level).unwrap().format(log_format);
    if config.env == Environment::Dev {
        logger.duplicate_to_stdout(Duplicate::All).start().unwrap();
    } else {
        let log_dir = config.log_dir();
        if let Err(e) = fs::create_dir_all(&log_dir) {
            eprintln!("Failed to create log directory {:?}: {}", log_dir, e);
        }
        logger
            .log_to_file(
                FileSpec::default()
                    .directory(&log_dir)
                    .basename("picfolio")
                    .discriminant("info"),
            )
            .duplicate_to_stdout(Duplicate::None)
            .filter(Box::new(LogLevelFilter::new(LevelFilter::Info)))
            .rotate(
                Criterion::Size(10_000_000),
                Naming::Numbers,
                Cleanup::KeepLogFiles(2),
            )
            .start()
            .unwrap();
    }
    info!("logger initialized");
    info!("loading config: {}", config);
}

const TS_DASHES_BLANK_COLONS_DOT_BLANK: &str = "%Y-%m-%d %H:%M:%S";

fn log_format(
    w: &mut dyn std::io::Write,
    now: &mut DeferredNow,
    record: &Record,
) -> Result<(), std::io::Error> {
    write!(
        w,
        "[{}] {} [{}:{}] ",
        now.format(TS_DASHES_BLANK_COLONS_DOT_BLANK),
        record.level(),
        record.file().unwrap_or("<unnamed>"),
        record.line().unwrap_or(0),
    )?;

    write!(w, "{}", &record.args())
}

struct LogLevelFilter {
    level: LevelFilter,
}

impl LogLevelFilter {
    fn new(level: LevelFilter) -> Self {
        Self { level }
    }
}

impl LogLineFilter for LogLevelFilter {
    fn write(
        &self,
        now: &mut DeferredNow,
        record: &Record,
        log_line_writer: &dyn LogLineWriter,
    ) -> std::io::Result<()> {
        if record.level().to_level_filter() <= self.level {
            // 写入日志
            log_line_writer.write(now, record)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::{Level, Record};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingWriter(AtomicUsize);

    impl LogLineWriter for CountingWriter {
        fn write(&self, _now: &mut DeferredNow, _record: &Record) -> std::io::Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    fn record(level: Level) -> Record<'static> {
        Record::builder()
            .args(format_args!("fixture message"))
            .level(level)
            .file(Some("fixture.rs"))
            .line(Some(42))
            .build()
    }

    #[test]
    fn log_format_includes_level_source_and_message() {
        let mut output = Vec::new();
        log_format(&mut output, &mut DeferredNow::new(), &record(Level::Info)).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.starts_with('['));
        assert!(output.contains("] INFO [fixture.rs:42] fixture message"));
    }

    #[test]
    fn level_filter_includes_more_severe_levels() {
        let filter = LogLevelFilter::new(LevelFilter::Info);
        let writer = CountingWriter(AtomicUsize::new(0));
        let mut now = DeferredNow::new();

        filter
            .write(&mut now, &record(Level::Info), &writer)
            .unwrap();
        filter
            .write(&mut now, &record(Level::Warn), &writer)
            .unwrap();

        filter
            .write(&mut now, &record(Level::Error), &writer)
            .unwrap();
        filter
            .write(&mut now, &record(Level::Debug), &writer)
            .unwrap();
        assert_eq!(writer.0.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn production_panic_is_written_to_log_and_stderr() {
        const CHILD_ROOT: &str = "PICFOLIO_TEST_PANIC_LOG_ROOT";
        if let Ok(root) = std::env::var(CHILD_ROOT) {
            install_panic_hook();
            let config: AppConfig = serde_json::from_value(serde_json::json!({
                "env": "prod",
                "storage": {"root": root, "data_dir": "data", "cache_dir": "cache"},
                "logging": {"dir": "logs"},
                "pixiv": {"encryption": {"key": "test-secret-pixiv-value"}},
                "channel": {"encryption": {"key": "test-secret-channel-value"}}
            }))
            .unwrap();
            init_log(&config);
            log::warn!("test warning");
            panic!("test startup panic");
        }

        let root =
            std::env::temp_dir().join(format!("picfolio-panic-test-{}", uuid::Uuid::new_v4()));
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "log::tests::production_panic_is_written_to_log_and_stderr",
                "--nocapture",
            ])
            .env(CHILD_ROOT, &root)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("test startup panic"));
        let contents = fs::read_dir(root.join("logs"))
            .unwrap()
            .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect::<String>();
        assert!(contents.contains("test warning"));
        assert!(contents.contains("test startup panic"));
        assert!(!contents.contains("test-secret-pixiv-value"));
        assert!(!contents.contains("test-secret-channel-value"));
        fs::remove_dir_all(root).unwrap();
    }
}
