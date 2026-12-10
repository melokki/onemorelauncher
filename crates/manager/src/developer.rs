//! Compiled only with the explicit dev-tools feature. No sampling loop.
use crate::app::Message;
use iced::{Task, futures::channel::oneshot};
use std::{path::Path, process::{Command, Stdio}};

#[derive(Default)]
pub struct State {
    pub busy: bool,
    pub resources: String,
    pub benchmark: String,
}
impl State {
    pub fn run(&mut self, benchmark: bool) -> Task<Message> {
        self.busy = true;
        let (send, receive) = oneshot::channel();
        let worker = std::thread::Builder::new().name("oml-developer".into()).spawn(move || {
            let result = if benchmark { run_benchmark() } else { resources() };
            let _ = send.send(result);
        });
        match worker {
            Ok(worker) => {
                drop(worker);
                Task::perform(async move { receive.await.unwrap_or_else(|_| Err("Measurement worker stopped".into())) }, move |result| Message::DeveloperFinished(benchmark, result))
            }
            Err(error) => Task::done(Message::DeveloperFinished(benchmark, Err(error.to_string()))),
        }
    }
    pub fn finish(&mut self, benchmark: bool, result: Result<String, String>) {
        self.busy = false;
        let target = if benchmark { &mut self.benchmark } else { &mut self.resources };
        *target = result.unwrap_or_else(|error| format!("Unavailable: {error}"));
    }
}

fn output(command: &mut Command) -> Result<String, String> {
    let result = command.stdin(Stdio::null()).output().map_err(|error| error.to_string())?;
    if !result.status.success() { return Err(format!("{} returned {}", command.get_program().to_string_lossy(), result.status)); }
    String::from_utf8(result.stdout).map_err(|error| error.to_string())
}

fn run_benchmark() -> Result<String, String> {
    let launcher = oml_ipc::desktop::current_companion(oml_ipc::desktop::LAUNCHER).map_err(|error| error.to_string())?;
    let result = output(Command::new(launcher).arg("--dev-benchmark"))?;
    Ok(format!("{}\nOptimized developer builds recommended.", result.trim()))
}

fn size(path: &Path) -> String {
    std::fs::metadata(path).map_or_else(|error| format!("Unavailable ({error})"), |m| format!("{:.2} MiB", m.len() as f64 / 1_048_576.0))
}

fn resources() -> Result<String, String> {
    let manager = std::env::current_exe().map_err(|error| error.to_string())?;
    let launcher = oml_ipc::desktop::current_companion(oml_ipc::desktop::LAUNCHER).map_err(|error| error.to_string())?;
    let mut report = format!("Launcher executable: {}\nManager executable: {}\n\n", size(&launcher), size(&manager));
    match oml_ipc::ipc::Endpoint::for_user().and_then(|endpoint| endpoint.developer_snapshot()) {
        Ok(snapshot) => {
            report.push_str(&format!("Launcher (PID {})\n{}\n\n", snapshot.pid, sample(snapshot.pid)));
            let ms = |value: Option<f64>| value.map_or_else(|| "Not measured yet".into(), |value| format!("{value:.3} ms"));
            report.push_str(&format!("Live launcher timings (since startup)\nDiscovery: {} · {} applications\nFirst window-open task: {}\nLatest window-open task: {} · {} opens\nFirst focus acquisition: {}\nLatest focus acquisition: {} · {} focuses\nLatest application filter: {}\nIcon cache: {} entries · last load {}\nWindow-open tasks are not first-paint measurements; focus acquisition is a closer proxy for the window becoming interactive.\n\n", ms(snapshot.discovery_ms), snapshot.applications, ms(snapshot.first_open_ms), ms(snapshot.last_open_ms), snapshot.window_opens, ms(snapshot.first_focus_ms), ms(snapshot.last_focus_ms), snapshot.window_focuses, ms(snapshot.last_filter_ms), snapshot.icon_cache_entries, ms(snapshot.last_icon_ms)));
            report.push_str(&format!("Plugin performance (since startup)\nActivation index: {}\nAccepted replies: {} · Failed replies: {}\n", ms(snapshot.activation_index_ms), snapshot.plugin_queries, snapshot.plugin_failures));
            for (label, timing) in [("First successful reply", snapshot.first_plugin_query), ("Latest successful reply", snapshot.last_plugin_query)] {
                if let Some(timing) = timing {
                    report.push_str(&format!("{label} · {}\nInput to accepted reply: {}\nWorker queue: {:.3} ms · Worker total: {:.3} ms\nPackage: {:.3} ms · Grants/settings: {:.3} ms\nProcess creation: {:.3} ms · Handshake: {:.3} ms\nQuery exchange: {:.3} ms · Artwork: {:.3} ms\n", timing.plugin, ms(timing.input_to_reply_ms), timing.queue_ms, timing.worker_ms, timing.package_ms, timing.authorization_ms, timing.spawn_ms, timing.handshake_ms, timing.query_ms, timing.artwork_ms));
                } else { report.push_str(&format!("{label}: Not measured yet\n")); }
            }
            report.push_str("First/latest are observations, not controlled cold/warm benchmarks. Reply timing is not first paint. No query text is recorded.\n\n");
        }
        Err(error) => report.push_str(&format!("Launcher PID unavailable: {error}\n\n")),
    }
    let pid = std::process::id();
    report.push_str(&format!("Manager (PID {pid})\n{}", sample(pid)));
    report.push_str("\n\n");
    report.push_str(&crate::marketplace::developer_report());
    Ok(report)
}

fn sample(pid: u32) -> String {
    let mut rows = Vec::new();
    match output(Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "rss="])) {
        Ok(value) => {
            if let Some(rss) = value.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                rows.push(format!("RSS: {:.2} MiB", rss as f64 / 1024.0));
            }
        }
        Err(error) => rows.push(format!("RSS unavailable: {error}")),
    }
    match cpu_interval(pid, std::time::Duration::from_millis(1000)) {
        Ok(cpu) => rows.push(format!("CPU (1s interval, approximate): {:.1}%", cpu)),
        Err(error) => rows.push(format!("CPU interval unavailable: {error}")),
    }
    #[cfg(target_os = "macos")]
    match output(Command::new("/usr/bin/vmmap").args(["-summary", &pid.to_string()])) {
        Ok(value) => {
            let footprint = footprint_lines(&value);
            if footprint.is_empty() { rows.push("Physical footprint unavailable in vmmap output".into()); }
            else { rows.extend(footprint); }
        }
        Err(error) => rows.push(format!("vmmap unavailable: {error}")),
    }
    #[cfg(target_os = "linux")]
    match std::fs::read_to_string(format!("/proc/{pid}/status")) {
        Ok(value) => {
            if let Some(line) = value.lines().find(|line| line.starts_with("VmHWM:")) { rows.push(format!("Peak RSS: {}", line.trim_start_matches("VmHWM:").trim())); }
        }
        Err(error) => rows.push(format!("Peak RSS unavailable: {error}")),
    }
    if rows.is_empty() { "No resource measurements available".into() } else { rows.join("\n") }
}

fn cpu_interval(pid: u32, wait: std::time::Duration) -> Result<f64, String> {
    let start = process_cpu_seconds(pid)?;
    std::thread::sleep(wait);
    let end = process_cpu_seconds(pid)?;
    let elapsed = wait.as_secs_f64();
    let delta = (end - start).max(0.0);
    Ok((delta / elapsed) * 100.0)
}

fn process_cpu_seconds(pid: u32) -> Result<f64, String> {
    let output = output(Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "time="]))?;
    let raw = output.lines().next().unwrap_or_default().trim();
    parse_ps_time(raw).ok_or_else(|| format!("Unrecognized ps time format: {raw}"))
}

fn parse_ps_time(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let (days, rest) = if let Some((days, rest)) = value.split_once('-') {
        (days.parse::<u64>().ok()?, rest)
    } else {
        (0, value)
    };
    let mut parts = rest.split(':').collect::<Vec<_>>();
    if parts.len() == 2 {
        parts.insert(0, "0");
    }
    if parts.len() != 3 {
        return None;
    }
    let hours = parts[0].parse::<u64>().ok()?;
    let minutes = parts[1].parse::<u64>().ok()?;
    let seconds = parts[2].parse::<f64>().ok()?;
    Some(days as f64 * 86_400.0 + hours as f64 * 3_600.0 + minutes as f64 * 60.0 + seconds)
}

#[cfg(any(target_os = "macos", test))]
fn footprint_lines(value: &str) -> Vec<String> {
    value.lines().map(str::trim).filter(|line| line.starts_with("Physical footprint:") || line.starts_with("Physical footprint (peak):")).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn footprint_parser_does_not_confuse_current_and_peak() {
        let rows = footprint_lines("Other: 3M\nPhysical footprint: 24.8M\n Physical footprint (peak): 48.7M\n");
        assert_eq!(rows, ["Physical footprint: 24.8M", "Physical footprint (peak): 48.7M"]);
    }

    #[test]
    fn ps_time_parser_supports_common_formats() {
        assert_eq!(parse_ps_time("00:01.50"), Some(1.5));
        assert_eq!(parse_ps_time("01:02:03"), Some(3723.0));
        assert_eq!(parse_ps_time("2-03:04:05"), Some(183_845.0));
        assert_eq!(parse_ps_time(""), None);
        assert_eq!(parse_ps_time("oops"), None);
    }
}
