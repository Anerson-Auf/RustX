use chrono::{DateTime, Local};
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
};

pub const ENDPOINTS: [(&str, [u8; 4]); 3] = [
    ("Cloudflare", [1; 4]),
    ("Google DNS", [8; 4]),
    ("Quad9", [9; 4]),
];
pub const INTERVALS: [u32; 5] = [1, 2, 5, 10, 30];
pub const RANGES: [u32; 5] = [300, 900, 3600, 21600, 86400];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Auto,
    Service(usize),
    Local,
}
impl Target {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr!("Automatic", "Автовыбор"),
            Self::Service(i) => ENDPOINTS[i].0,
            Self::Local => tr!("Traffic only", "Только трафик"),
        }
    }
    pub fn addresses(self) -> &'static str {
        match self {
            Self::Auto => "1.1.1.1, 8.8.8.8, 9.9.9.9",
            Self::Service(0) => "1.1.1.1",
            Self::Service(1) => "8.8.8.8",
            Self::Service(_) => "9.9.9.9",
            Self::Local => "",
        }
    }
    pub fn indices(self) -> std::ops::Range<usize> {
        match self {
            Self::Service(i) => i..i + 1,
            Self::Auto => 0..3,
            Self::Local => 0..0,
        }
    }
}

pub fn echo(ip: [u8; 4]) -> Option<f32> {
    let handle = unsafe { IcmpCreateFile() };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return None;
    }
    let message = b"RustX";
    // The aligned buffer includes the reply header, echoed bytes and room for an ICMP error.
    let mut buffer = [0u64; 32];
    let start = Instant::now();
    let address = u32::from_ne_bytes(ip);
    let count = unsafe {
        IcmpSendEcho(
            handle,
            address,
            message.as_ptr().cast(),
            message.len() as u16,
            ptr::null(),
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            2000,
        )
    };
    let elapsed = start.elapsed().as_secs_f32() * 1000.;
    unsafe {
        IcmpCloseHandle(handle);
    }
    if count == 0 {
        return None;
    }
    // Only read the fixed-size header returned by IP Helper, never its borrowed pointers.
    let reply = unsafe { buffer.as_ptr().cast::<ICMP_ECHO_REPLY>().read_unaligned() };
    if reply.Status != 0 || reply.Address != address {
        return None;
    }
    Some(if reply.RoundTripTime == 0 {
        elapsed
    } else {
        reply.RoundTripTime as f32
    })
}

#[derive(Clone, Copy)]
struct Adapter {
    id: u64,
    bytes: [u64; 2],
}
#[derive(Default)]
pub struct Counters(Vec<Adapter>);

pub fn counters() -> Counters {
    let mut ptr = ptr::null_mut();
    if unsafe { GetIfTable2(&mut ptr) } != 0 || ptr.is_null() {
        return Counters::default();
    }
    struct Table(*mut MIB_IF_TABLE2);
    impl Drop for Table {
        fn drop(&mut self) {
            unsafe { FreeMibTable(self.0.cast()) }
        }
    }
    let table = Table(ptr);
    // MIB_IF_TABLE2 ends in a variable-length array allocated by Windows.
    let rows = unsafe {
        std::slice::from_raw_parts(
            ptr::addr_of!((*table.0).Table).cast::<MIB_IF_ROW2>(),
            (*table.0).NumEntries as usize,
        )
    };
    let mut adapters = Vec::new();
    for row in rows {
        if row.OperStatus == IfOperStatusUp
            && row.Type != IF_TYPE_SOFTWARE_LOOPBACK
            && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
        {
            adapters.push(Adapter {
                id: unsafe { row.InterfaceLuid.Value },
                bytes: [row.InOctets, row.OutOctets],
            });
        }
    }
    Counters(adapters)
}

impl Counters {
    pub fn rates(&self, older: &Self, elapsed: Duration) -> Option<[f32; 2]> {
        if elapsed.is_zero() {
            return None;
        }
        let mut totals = [0u64; 2];
        let mut found = false;
        for new in &self.0 {
            if let Some(old) = older.0.iter().find(|old| old.id == new.id) {
                for (i, total) in totals.iter_mut().enumerate() {
                    *total = total.saturating_add(new.bytes[i].saturating_sub(old.bytes[i]));
                }
                found = true;
            }
        }
        found.then(|| totals.map(|n| n as f32 / elapsed.as_secs_f32()))
    }
}

#[derive(Clone, Copy)]
pub struct Sample {
    pub at: i64,
    pub ping: Option<(usize, f32)>,
    pub rates: Option<[f32; 2]>,
    pub gap: bool,
}
impl Sample {
    pub fn fastest(
        replies: impl IntoIterator<Item = (usize, Option<f32>)>,
    ) -> Option<(usize, f32)> {
        replies
            .into_iter()
            .filter_map(|(i, r)| r.map(|ms| (i, ms)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
    pub fn ms(self) -> Option<f32> {
        self.ping.map(|v| v.1)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Waiting,
    Checking,
    Online,
    Offline,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => tr!("Ready", "Готово"),
            Self::Checking => tr!("Retrying", "Повтор"),
            Self::Online => tr!("Connected", "Есть связь"),
            Self::Offline => tr!("No reply", "Нет ответа"),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Event {
    pub at: i64,
    pub status: State,
    pub target: Target,
}
pub fn time(at: i64, format: &str) -> String {
    DateTime::from_timestamp_millis(at)
        .map(|d| d.with_timezone(&Local).format(format).to_string())
        .unwrap_or_default()
}
impl Event {
    pub fn line(self) -> String {
        let state = if self.status == State::Online {
            "Connected"
        } else {
            "Disconnected"
        };
        format!(
            "{} - {state}. [{}]\n",
            time(self.at, "%Y-%m-%d %H:%M:%S"),
            self.target.addresses()
        )
    }
}
#[derive(Default)]
pub struct History {
    pub samples: VecDeque<Sample>,
    pub events: VecDeque<Event>,
    pub target: Target,
    confirmed: Option<bool>,
    retry: bool,
}
impl History {
    pub fn state(&self) -> State {
        if self.retry {
            return State::Checking;
        }
        match self.confirmed {
            Some(true) => State::Online,
            Some(false) => State::Offline,
            None => State::Waiting,
        }
    }
    pub fn reset_connection(&mut self) {
        self.confirmed = None;
        self.retry = false;
    }
    pub fn select(&mut self, target: Target) {
        if target != self.target {
            self.target = target;
            self.samples.clear();
            self.reset_connection();
        }
    }
    pub fn push(&mut self, mut sample: Sample) -> Option<Event> {
        if self.samples.back().is_some_and(|s| s.at > sample.at) {
            self.samples.clear();
            sample.gap = true;
        }
        while self.samples.len() >= 86400
            || self
                .samples
                .front()
                .is_some_and(|v| sample.at - v.at > 86_400_000)
        {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        if self.target == Target::Local {
            return None;
        }
        let ok = sample.ping.is_some();
        if !ok && !self.retry && self.confirmed != Some(false) {
            self.retry = true;
            return None;
        }
        self.retry = false;
        if self.confirmed == Some(ok) {
            return None;
        }
        self.confirmed = Some(ok);
        let event = Event {
            at: sample.at,
            status: self.state(),
            target: self.target,
        };
        if self.events.len() == 1000 {
            self.events.pop_back();
        }
        self.events.push_front(event);
        Some(event)
    }
    pub fn visible(&self, range: u32) -> impl Iterator<Item = &Sample> {
        let limit = self.samples.back().map(|s| s.at).unwrap_or_default() - i64::from(range) * 1000;
        self.samples
            .range(self.samples.partition_point(|s| s.at < limit)..)
    }
    pub fn stats(&self, range: u32) -> Stats {
        let mut stats = Stats::default();
        let mut values = Vec::new();
        let mut sum = 0.;
        let mut previous = None;
        let mut variation = 0.;
        let mut pairs = 0;
        for s in self.visible(range) {
            stats.total += 1;
            if s.gap {
                previous = None;
            }
            if let Some(v) = s.ms() {
                if let Some(last) = previous {
                    variation += f32::abs(v - last);
                    pairs += 1;
                }
                previous = Some(v);
                sum += v;
                values.push(v);
            } else {
                previous = None;
            }
        }
        stats.success = values.len();
        if !values.is_empty() {
            stats.average = Some(sum / values.len() as f32);
            let i = (values.len() * 95).div_ceil(100) - 1;
            stats.p95 = Some(*values.select_nth_unstable_by(i, f32::total_cmp).1);
        }
        if pairs > 0 {
            stats.jitter = Some(variation / pairs as f32);
        }
        stats
    }
}
#[derive(Default)]
pub struct Stats {
    pub total: usize,
    pub success: usize,
    pub average: Option<f32>,
    pub p95: Option<f32>,
    pub jitter: Option<f32>,
}

#[derive(Clone, Copy, Default)]
pub struct Column {
    pub first: Option<f32>,
    pub last: Option<f32>,
    pub min: f32,
    pub max: f32,
    pub missing: bool,
    pub gap: bool,
}
impl Column {
    fn add(&mut self, value: Option<f32>, gap: bool) {
        self.gap |= gap;
        if let Some(v) = value {
            if self.first.is_none() {
                self.first = Some(v);
                self.min = v;
            }
            self.min = self.min.min(v);
            self.max = self.max.max(v);
            self.last = Some(v);
        } else {
            self.missing = true;
        }
    }
}

pub struct Chart {
    pub columns: Vec<[Column; 2]>,
    pub peak: f32,
    pub start: i64,
    pub end: i64,
}
impl History {
    pub fn chart(&self, range: u32, traffic: bool, width: usize) -> Chart {
        let width = width.clamp(2, 1200);
        let mut columns = vec![[Column::default(); 2]; width];
        let end = self.samples.back().map(|s| s.at).unwrap_or_default();
        let start = if range == 86400 {
            self.samples
                .front()
                .map(|s| s.at)
                .unwrap_or(end)
                .min(end - 1000)
        } else {
            end - i64::from(range) * 1000
        };
        let mut peak = 0f32;
        for s in self.visible(range) {
            let i = ((s.at - start) * (width - 1) as i64 / (end - start))
                .clamp(0, (width - 1) as i64) as usize;
            if traffic {
                for (j, series) in columns[i].iter_mut().enumerate() {
                    let v = s.rates.map(|r| r[j]);
                    series.add(v, s.gap);
                    peak = peak.max(v.unwrap_or_default());
                }
            } else {
                columns[i][0].add(s.ms(), s.gap);
                peak = peak.max(s.ms().unwrap_or_default());
            }
        }
        Chart {
            columns,
            peak,
            start,
            end,
        }
    }
}

pub fn log_path() -> PathBuf {
    crate::config::root().join("NetworkMonitor.log")
}
pub fn write_log(path: &Path, event: Option<Event>) -> io::Result<()> {
    static LOG: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOG
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    if event.is_none() || f.metadata()?.len() > 2 * 1024 * 1024 {
        f.set_len(0)?;
    }
    if let Some(e) = event {
        f.seek(SeekFrom::End(0))?;
        f.write_all(e.line().as_bytes())?;
    }
    Ok(())
}
pub fn export(path: &Path, target: Target, samples: &[Sample]) -> anyhow::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut out = io::BufWriter::new(&mut file);
        writeln!(
            out,
            "timestamp,target,fastest,latency_ms,received_Bps,sent_Bps"
        )?;
        for s in samples {
            let (host, ms) = s
                .ping
                .map(|(i, ms)| (ENDPOINTS[i].0, format!("{ms:.2}")))
                .unwrap_or_default();
            let [rx, tx] = s
                .rates
                .map(|rates| rates.map(|r| format!("{r:.0}")))
                .unwrap_or_default();
            writeln!(
                out,
                "{},\"{}\",{host},{ms},{rx},{tx}",
                time(s.at, "%Y-%m-%dT%H:%M:%S%.3f%:z"),
                target.addresses()
            )?;
        }
        out.flush()?;
    }
    file.persist_noclobber(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(second: i64, ms: Option<f32>) -> Sample {
        Sample {
            at: second * 1000,
            ping: ms.map(|n| (0, n)),
            rates: None,
            gap: false,
        }
    }
    #[test]
    fn loopback_only_and_local_counters() {
        if std::env::var_os("RUSTX_TEST_NETWORK").is_none() {
            return;
        }
        assert!(echo([127, 0, 0, 1]).is_some());
        let a = counters();
        let _ = counters().rates(&a, Duration::from_secs(1));
    }
    #[test]
    fn fastest_success_and_second_miss_before_outage() {
        assert_eq!(
            Sample::fastest([(0, None), (1, Some(12.)), (2, Some(9.))]),
            Some((2, 9.))
        );
        let mut h = History::default();
        for (i, ping) in [Some(12.), None, Some(18.), None, None, None, Some(5.)]
            .into_iter()
            .enumerate()
        {
            h.push(sample(i as i64, ping));
            if i == 1 || i == 3 {
                assert_eq!(h.state(), State::Checking);
            }
        }
        assert_eq!(h.events.len(), 3);
        assert_eq!(h.events[1].status, State::Offline);
        assert_eq!(h.events[1].at, 4000);
        assert_eq!(h.state(), State::Online);
        let stats = h.stats(300);
        assert_eq!((stats.total, stats.success), (7, 3));
        assert_eq!(stats.jitter, None);
        h.select(Target::Local);
        assert!(h.samples.is_empty());
        h.push(sample(50, None));
        assert_eq!(h.events.len(), 3);
        assert_eq!(h.state(), State::Waiting);
    }
    #[test]
    fn bounded_history_visible_range_and_spikes() {
        let mut h = History::default();
        for i in 0..90000 {
            h.push(sample(i, Some(10.)));
        }
        h.push(sample(90000, Some(150.)));
        h.push(sample(90001, None));
        h.push(sample(90002, Some(9.)));
        assert_eq!(h.samples.len(), 86400);
        let chart = h.chart(86400, false, 100000);
        assert_eq!(chart.columns.len(), 1200);
        assert_eq!(chart.peak, 150.);
        assert!(chart.columns.iter().any(|b| b[0].missing));
        assert!(
            chart
                .columns
                .iter()
                .any(|b| b[0].min == 10. && b[0].max == 150.)
        );
        let stats = h.stats(300);
        assert_eq!(stats.success, 300);
        assert_eq!(stats.p95, Some(10.));
        assert!(stats.jitter.is_some());
        h.push(sample(2, Some(7.)));
        assert_eq!(h.samples.len(), 1);
        assert!(h.samples[0].gap);
    }
    #[test]
    fn counters_ignore_new_adapters_and_resets() {
        let old = Counters(vec![Adapter {
            id: 3,
            bytes: [50, 100],
        }]);
        let now = Counters(vec![
            Adapter {
                id: 3,
                bytes: [30, 500],
            },
            Adapter {
                id: 4,
                bytes: [6000, 4000],
            },
        ]);
        assert_eq!(now.rates(&old, Duration::from_secs(2)), Some([0., 200.]));
        assert_eq!(now.rates(&old, Duration::ZERO), None);
    }
    #[test]
    fn csv_preserves_existing_files_and_log_clears_explicitly() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("samples.csv");
        let s = sample(100, Some(25.5));
        export(&file, Target::Auto, &[s]).unwrap();
        assert!(export(&file, Target::Auto, &[]).is_err());
        assert!(
            fs::read_to_string(file)
                .unwrap()
                .contains("\"1.1.1.1, 8.8.8.8, 9.9.9.9\",Cloudflare,25.50")
        );
        let path = dir.path().join("NetworkMonitor.log");
        let e = History::default().push(s);
        write_log(&path, e).unwrap();
        write_log(&path, e).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 2);
        write_log(&path, None).unwrap();
        assert_eq!(path.metadata().unwrap().len(), 0);
    }
}
