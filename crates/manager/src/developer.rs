//! Compiled only with the explicit dev-tools feature. No sampling loop.
use crate::app::Message;
use iced::{Task, futures::channel::oneshot};
use std::{collections::BTreeMap, path::Path, process::{Command, Stdio}, time::{Duration, Instant}};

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
    let snapshot = oml_ipc::ipc::Endpoint::for_user().and_then(|endpoint| endpoint.developer_snapshot());
    let manager_pid = std::process::id();
    let mut pids = vec![manager_pid];
    if let Ok(snapshot) = &snapshot { pids.push(snapshot.pid); }
    // Let the button/state redraw settle, then measure both processes together,
    // before vmmap and marketplace inspection can perturb the measurement.
    std::thread::sleep(Duration::from_millis(250));
    let cpu = cpu_interval(&pids, Duration::from_secs(3));
    match snapshot {
        Ok(snapshot) => {
            report.push_str(&format!("Launcher (PID {})\n{}\n\n", snapshot.pid, sample(snapshot.pid, &cpu)));
            let ms = |value: Option<f64>| value.map_or_else(|| "Not measured yet".into(), |value| format!("{value:.3} ms"));
            report.push_str(&format!("Live launcher timings (since startup)\nDiscovery (request to UI delivery): {} · {} applications\nDiscovery worker: {} · delivery: {}\nCatalogue indexing: {}\nDesktop initialization: {}\nFirst window-open task: {}\nLatest window-open task: {} · {} opens\nFirst focus acquisition: {}\nLatest focus acquisition: {} · {} focuses\nLatest application filter: {}\nIcon cache: {} entries · last load {}\nWindow-open tasks are not first-paint measurements; focus acquisition is a closer proxy for the window becoming interactive.\n\n", ms(snapshot.discovery_ms), snapshot.applications, ms(snapshot.discovery_worker_ms), ms(snapshot.discovery_delivery_ms), ms(snapshot.catalogue_index_ms), ms(snapshot.desktop_init_ms), ms(snapshot.first_open_ms), ms(snapshot.last_open_ms), snapshot.window_opens, ms(snapshot.first_focus_ms), ms(snapshot.last_focus_ms), snapshot.window_focuses, ms(snapshot.last_filter_ms), snapshot.icon_cache_entries, ms(snapshot.last_icon_ms)));
            report.push_str(&format!("Plugin performance (since startup)\nActivation index: {}\nAccepted replies: {} · Failed replies: {}\n", ms(snapshot.activation_index_ms), snapshot.plugin_queries, snapshot.plugin_failures));
            for (label, timing) in [("First successful reply", snapshot.first_plugin_query), ("Latest successful reply", snapshot.last_plugin_query)] {
                if let Some(timing) = timing {
                    let process = timing.process_id.map_or_else(|| "unknown PID".into(), |pid| format!("PID {pid}"));
                    let session = if timing.reused_session { "reused session" } else { "new process" };
                    report.push_str(&format!("{label} · {} · {session} · {process} (at reply)\nInput to accepted reply: {}\nWorker queue: {:.3} ms · Worker total: {:.3} ms\nPackage: {:.3} ms · Grants/settings: {:.3} ms\nProcess creation: {:.3} ms · Handshake: {:.3} ms\nQuery exchange: {:.3} ms · Artwork: {:.3} ms\n", timing.plugin, ms(timing.input_to_reply_ms), timing.queue_ms, timing.worker_ms, timing.package_ms, timing.authorization_ms, timing.spawn_ms, timing.handshake_ms, timing.query_ms, timing.artwork_ms));
                } else { report.push_str(&format!("{label}: Not measured yet\n")); }
            }
            report.push_str("First/latest are observations, not controlled cold/warm benchmarks. Reply timing is not first paint. Process IDs refer to the reply, not live processes. No query text is recorded.\n\n");
        }
        Err(error) => report.push_str(&format!("Launcher PID unavailable: {error}\n\n")),
    }
    report.push_str(&format!("Manager (PID {manager_pid})\n{}", sample(manager_pid, &cpu)));
    report.push_str("\n\n");
    report.push_str(&crate::marketplace::developer_report());
    Ok(report)
}

fn sample(pid: u32, cpu: &Result<CpuInterval, String>) -> String {
    let mut rows = Vec::new();
    match output(Command::new("/bin/ps").args(["-p", &pid.to_string(), "-o", "rss="])) {
        Ok(value) => {
            if let Some(rss) = value.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                rows.push(format!("RSS: {:.2} MiB", rss as f64 / 1024.0));
            }
        }
        Err(error) => rows.push(format!("RSS unavailable: {error}")),
    }
    match cpu {
        Ok(interval) => match interval.percent.get(&pid) {
            Some(percent) => rows.push(format!("CPU ({:.2}s shared interval, approximate): {percent:.1}%", interval.elapsed.as_secs_f64())),
            None => rows.push("CPU interval unavailable: missing or decreasing process CPU time".into()),
        },
        Err(error) => rows.push(format!("CPU interval unavailable: {error}")),
    }
    #[cfg(target_os = "linux")]
    rows.push("CPU precision is limited by ps cumulative time resolution on Linux.".into());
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

struct CpuInterval {
    elapsed: Duration,
    percent: BTreeMap<u32, f64>,
}

fn cpu_interval(pids: &[u32], wait: Duration) -> Result<CpuInterval, String> {
    let start = process_cpu_seconds(pids)?;
    std::thread::sleep(wait);
    let end = process_cpu_seconds(pids)?;
    let elapsed = end.0.saturating_duration_since(start.0);
    Ok(CpuInterval { elapsed, percent: cpu_percent(&start.1, &end.1, elapsed) })
}

fn cpu_percent(start: &BTreeMap<u32, f64>, end: &BTreeMap<u32, f64>, elapsed: Duration) -> BTreeMap<u32, f64> {
    if elapsed.is_zero() { return BTreeMap::new(); }
    start.iter().filter_map(|(&pid, &before)| {
        let delta = *end.get(&pid)? - before;
        (delta.is_finite() && delta >= 0.0).then_some((pid, delta / elapsed.as_secs_f64() * 100.0))
    }).collect()
}

fn process_cpu_seconds(pids: &[u32]) -> Result<(Instant, BTreeMap<u32, f64>), String> {
    let ids = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let before = Instant::now();
    let value = output(Command::new("/bin/ps").env("LC_ALL", "C").args(["-p", &ids, "-o", "pid=", "-o", "time="]))?;
    let midpoint = before + before.elapsed() / 2;
    let times = parse_cpu_rows(&value);
    if times.is_empty() { return Err("No process CPU times returned by ps".into()); }
    Ok((midpoint, times))
}

fn parse_cpu_rows(value: &str) -> BTreeMap<u32, f64> {
    value.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let pid = fields.next()?.parse().ok()?;
        let time = parse_ps_time(fields.next()?)?;
        Some((pid, time))
    }).collect()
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
    let minutes_only = parts.len() == 2;
    if minutes_only {
        parts.insert(0, "0");
    }
    if parts.len() != 3 {
        return None;
    }
    let hours = parts[0].parse::<u64>().ok()?;
    let minutes = parts[1].parse::<u64>().ok()?;
    let seconds = parts[2].parse::<f64>().ok()?;
    if !seconds.is_finite() || !(0.0..60.0).contains(&seconds) || (!minutes_only && minutes >= 60) { return None; }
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
        assert_eq!(parse_ps_time("75:01.50"), Some(4501.5));
        assert_eq!(parse_ps_time("01:02:03"), Some(3723.0));
        assert_eq!(parse_ps_time("2-03:04:05"), Some(183_845.0));
        assert_eq!(parse_ps_time(""), None);
        assert_eq!(parse_ps_time("oops"), None);
    }

    #[test]
    fn shared_cpu_interval_uses_actual_duration_and_ignores_missing_or_reset_counters() {
        let start = parse_cpu_rows("12 00:01.00\n34 00:02.00\n56 00:03.00\n78 00:04.00\n");
        let end = parse_cpu_rows("12 00:01.75\n34 00:05.00\n56 00:01.00\ninvalid row\n");
        let values = cpu_percent(&start, &end, Duration::from_secs(3));
        assert_eq!(values, BTreeMap::from([(12, 25.0), (34, 100.0)]));
        assert!(cpu_percent(&start, &end, Duration::ZERO).is_empty());
        assert_eq!(parse_ps_time("00:NaN"), None);
    }
}
