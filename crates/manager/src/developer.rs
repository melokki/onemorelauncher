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
            report.push_str(&format!("Live launcher timings (since startup)\nDiscovery: {} · {} applications\nFirst window-open task: {}\nLatest window-open task: {} · {} opens\nLatest application filter: {}\nIcon cache: {} entries · last load {}\nWindow-open tasks are not first-paint measurements.\n\n", ms(snapshot.discovery_ms), snapshot.applications, ms(snapshot.first_open_ms), ms(snapshot.last_open_ms), snapshot.window_opens, ms(snapshot.last_filter_ms), snapshot.icon_cache_entries, ms(snapshot.last_icon_ms)));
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
    match output(Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "rss=", "-o", "%cpu="])) {
        Ok(value) => {
            let mut fields = value.split_whitespace();
            if let Some(rss) = fields.next().and_then(|s| s.parse::<u64>().ok()) { rows.push(format!("RSS: {:.2} MiB", rss as f64 / 1024.0)); }
            if let Some(cpu) = fields.next() { rows.push(format!("CPU (ps reported, not an idle interval): {cpu}%")); }
        }
        Err(error) => rows.push(format!("ps unavailable: {error}")),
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
}
