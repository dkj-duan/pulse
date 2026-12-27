//! 分钟级历史数据：SQLite 持久化，保留 14 天。

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 单条分钟聚合记录
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinuteStat {
    /// 分钟起点（毫秒时间戳，向下取整）
    pub ts: i64,
    pub cpu_avg: f64,
    pub cpu_max: f64,
    pub mem_avg: f64,
    pub mem_max: f64,
    /// GPU 利用率；无法获取时为 null
    pub gpu_avg: Option<f64>,
    pub gpu_max: Option<f64>,
    pub net_rx_avg: f64,
    pub net_tx_avg: f64,
    /// 该分钟网络流量总量（字节）
    pub net_rx_bytes: i64,
    pub net_tx_bytes: i64,
    pub disk_r_avg: f64,
    pub disk_w_avg: f64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertEntry {
    pub ts: i64,
    pub rule: String,
    pub message: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySummary {
    pub avg_cpu: f64,
    pub max_cpu: f64,
    pub max_mem: f64,
    pub avg_mem: f64,
    pub rx_total: i64,
    pub tx_total: i64,
    pub minutes: i64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpikeProc {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
    pub disk_bps: u64,
    pub net_bps: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpikeSnapshot {
    pub ts: i64,
    pub kind: String,
    pub value: f64,
    pub summary: String,
    pub top_procs: Vec<SpikeProc>,
}

impl SpikeSnapshot {
    pub fn new(sample: &crate::sampler::Sample, kind: &str, value: f64, summary: String) -> Self {
        Self {
            ts: sample.ts as i64,
            kind: kind.into(),
            value,
            summary,
            top_procs: sample
                .top_procs
                .iter()
                .take(5)
                .map(|p| SpikeProc {
                    pid: p.pid,
                    name: p.name.clone(),
                    cpu: p.cpu,
                    mem: p.mem,
                    disk_bps: p.disk_bps,
                    net_bps: p.net_bps,
                })
                .collect(),
        }
    }
}

const RETENTION_DAYS: i64 = 14;

pub struct HistoryDb {
    conn: Mutex<Connection>,
}

impl HistoryDb {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;
            PRAGMA cache_size=-1024;
            PRAGMA temp_store=FILE;
            CREATE TABLE IF NOT EXISTS spike_snapshots (
                ts INTEGER PRIMARY KEY,
                kind TEXT NOT NULL,
                value REAL NOT NULL,
                summary TEXT NOT NULL,
                top_procs_json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS minute_stats (
                ts           INTEGER PRIMARY KEY,
                cpu_avg      REAL NOT NULL,
                cpu_max      REAL NOT NULL,
                mem_avg      REAL NOT NULL,
                mem_max      REAL NOT NULL,
                gpu_avg      REAL,
                gpu_max      REAL,
                net_rx_avg   REAL NOT NULL,
                net_tx_avg   REAL NOT NULL,
                net_rx_bytes INTEGER NOT NULL,
                net_tx_bytes INTEGER NOT NULL,
                disk_r_avg   REAL NOT NULL,
                disk_w_avg   REAL NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_minute_stats_ts ON minute_stats(ts);
            CREATE TABLE IF NOT EXISTS alert_log (
                ts      INTEGER PRIMARY KEY,
                rule    TEXT NOT NULL,
                message TEXT NOT NULL
            );",
        )
        .map_err(|e| e.to_string())?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.prune();
        Ok(db)
    }

    pub fn prune(&self) {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let cutoff = now_ms() - RETENTION_DAYS * 86_400_000;
        for table in ["minute_stats", "spike_snapshots"] {
            let _ = conn.execute(&format!("DELETE FROM {table} WHERE ts < ?1"), [cutoff]);
        }
    }

    pub fn insert_spike(&self, s: &SpikeSnapshot) {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let Ok(json) = serde_json::to_string(&s.top_procs) else {
            return;
        };
        // 同一帧可能同时触发多条规则，冲突时顺延毫秒，保留所有归因。
        let mut ts = s.ts;
        loop {
            match conn.execute(
                "INSERT INTO spike_snapshots (ts,kind,value,summary,top_procs_json)
                VALUES (?1,?2,?3,?4,?5) ON CONFLICT(ts) DO NOTHING",
                rusqlite::params![ts, s.kind, s.value, s.summary, json],
            ) {
                Ok(0) if ts < i64::MAX => ts += 1,
                Err(e) => {
                    eprintln!("写入尖峰记录失败：{e}");
                    break;
                }
                _ => break,
            }
        }
    }

    pub fn spike_snapshots(&self, start_ms: i64, end_ms: i64) -> Vec<SpikeSnapshot> {
        self.limited_spikes(start_ms, end_ms, -1)
    }
    pub fn limited_spikes(&self, start_ms: i64, end_ms: i64, limit: i64) -> Vec<SpikeSnapshot> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let Ok(mut stmt) = conn.prepare(
            "SELECT ts,kind,value,summary,top_procs_json FROM spike_snapshots
             WHERE ts BETWEEN ?1 AND ?2 ORDER BY ts DESC LIMIT ?3",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([start_ms, end_ms, limit], |r| {
            Ok(SpikeSnapshot {
                ts: r.get(0)?,
                kind: r.get(1)?,
                value: r.get(2)?,
                summary: r.get(3)?,
                top_procs: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
            })
        }) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    pub fn insert(&self, stat: &MinuteStat) {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let _ = conn.execute(
            "INSERT OR REPLACE INTO minute_stats
             (ts, cpu_avg, cpu_max, mem_avg, mem_max, gpu_avg, gpu_max,
              net_rx_avg, net_tx_avg, net_rx_bytes, net_tx_bytes, disk_r_avg, disk_w_avg)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            rusqlite::params![
                stat.ts,
                stat.cpu_avg,
                stat.cpu_max,
                stat.mem_avg,
                stat.mem_max,
                stat.gpu_avg,
                stat.gpu_max,
                stat.net_rx_avg,
                stat.net_tx_avg,
                stat.net_rx_bytes,
                stat.net_tx_bytes,
                stat.disk_r_avg,
                stat.disk_w_avg
            ],
        );
    }

    pub fn range(&self, start_ms: i64, end_ms: i64) -> Vec<MinuteStat> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let mut stmt = match conn.prepare(
            "SELECT ts, cpu_avg, cpu_max, mem_avg, mem_max, gpu_avg, gpu_max,
                    net_rx_avg, net_tx_avg, net_rx_bytes, net_tx_bytes, disk_r_avg, disk_w_avg
             FROM minute_stats WHERE ts BETWEEN ?1 AND ?2 ORDER BY ts",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([start_ms, end_ms], |r| {
            Ok(MinuteStat {
                ts: r.get(0)?,
                cpu_avg: r.get(1)?,
                cpu_max: r.get(2)?,
                mem_avg: r.get(3)?,
                mem_max: r.get(4)?,
                gpu_avg: r.get(5)?,
                gpu_max: r.get(6)?,
                net_rx_avg: r.get(7)?,
                net_tx_avg: r.get(8)?,
                net_rx_bytes: r.get(9)?,
                net_tx_bytes: r.get(10)?,
                disk_r_avg: r.get(11)?,
                disk_w_avg: r.get(12)?,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// 告警写入历史库
    pub fn log_alert(&self, ts: i64, rule: &str, message: &str) {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let _ = conn.execute(
            "INSERT OR REPLACE INTO alert_log (ts, rule, message) VALUES (?1, ?2, ?3)",
            rusqlite::params![ts, rule, message],
        );
    }

    pub fn alert_log(&self, limit: u32) -> Vec<AlertEntry> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let mut stmt = match conn
            .prepare("SELECT ts, rule, message FROM alert_log ORDER BY ts DESC LIMIT ?1")
        {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([limit], |r| {
            Ok(AlertEntry {
                ts: r.get(0)?,
                rule: r.get(1)?,
                message: r.get(2)?,
            })
        });
        match rows {
            Ok(iter) => iter.filter_map(|r| r.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn clear_alert_log(&self) {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let _ = conn.execute("DELETE FROM alert_log", []);
    }

    pub fn summary(&self, start_ms: i64) -> HistorySummary {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let result = conn.query_row(
            "SELECT AVG(cpu_avg), MAX(cpu_max), AVG(mem_avg), MAX(mem_max),
                    COALESCE(SUM(net_rx_bytes),0), COALESCE(SUM(net_tx_bytes),0), COUNT(*)
             FROM minute_stats WHERE ts >= ?1",
            [start_ms],
            |r| {
                Ok(HistorySummary {
                    avg_cpu: r.get(0)?,
                    max_cpu: r.get(1)?,
                    avg_mem: r.get(2)?,
                    max_mem: r.get(3)?,
                    rx_total: r.get(4)?,
                    tx_total: r.get(5)?,
                    minutes: r.get(6)?,
                })
            },
        );
        result.unwrap_or(HistorySummary {
            avg_cpu: 0.0,
            max_cpu: 0.0,
            avg_mem: 0.0,
            max_mem: 0.0,
            rx_total: 0,
            tx_total: 0,
            minutes: 0,
        })
    }

    /// 某时刻以来的累计网络流量（收 + 发，字节）
    pub fn net_bytes_since(&self, start_ms: i64) -> u64 {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        conn.query_row(
            "SELECT COALESCE(SUM(net_rx_bytes + net_tx_bytes),0) FROM minute_stats WHERE ts >= ?1",
            [start_ms],
            |r| r.get::<_, i64>(0).map(|v| v.max(0) as u64),
        )
        .unwrap_or(0)
    }

    /// 导出区间数据为 CSV（UTF-8 带 BOM，Excel 可直接打开），返回行数
    pub fn export_csv(&self, path: &Path, start_ms: i64, end_ms: i64) -> Result<u32, String> {
        use chrono::Local;

        let rows = self.range(start_ms, end_ms);
        let mut out = String::with_capacity(rows.len() * 96 + 160);
        out.push_str(
            "\u{FEFF}时间,CPU均值(%),CPU峰值(%),内存均值(%),内存峰值(%),GPU均值(%),\
             下行速率(B/s),上行速率(B/s),下行流量(B),上行流量(B),磁盘读(B/s),磁盘写(B/s)\n",
        );
        for s in &rows {
            let time = chrono::DateTime::from_timestamp_millis(s.ts)
                .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|| s.ts.to_string());
            out.push_str(&format!(
                "{},{:.1},{:.1},{:.1},{:.1},{},{:.0},{:.0},{},{},{:.0},{:.0}\n",
                time,
                s.cpu_avg,
                s.cpu_max,
                s.mem_avg,
                s.mem_max,
                s.gpu_avg.map(|g| format!("{g:.1}")).unwrap_or_default(),
                s.net_rx_avg,
                s.net_tx_avg,
                s.net_rx_bytes,
                s.net_tx_bytes,
                s.disk_r_avg,
                s.disk_w_avg
            ));
        }
        std::fs::write(path, out).map_err(|e| format!("写入文件失败：{e}"))?;
        Ok(rows.len() as u32)
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[test]
fn spike_collision_retention_and_json() {
    let db = HistoryDb::open(Path::new(":memory:")).unwrap();
    let now = now_ms();
    let mut s = SpikeSnapshot {
        ts: now,
        kind: "cpu".into(),
        value: 91.,
        summary: "CPU".into(),
        top_procs: vec![SpikeProc {
            pid: 1,
            name: "test".into(),
            cpu: 90.,
            mem: 5,
            disk_bps: 300,
            net_bps: 10,
        }],
    };
    db.insert_spike(&s);
    s.kind = "alert".into();
    db.insert_spike(&s);
    s.ts -= 15 * 86_400_000;
    db.insert_spike(&s);
    db.prune();
    let rows = db.spike_snapshots(0, now + 10);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind, "alert");
    assert_eq!(rows[1].top_procs[0].disk_bps, 300);
    assert_eq!(db.spike_snapshots(now, now).len(), 1);
}
#[test]
fn wal_and_persisted_spike() {
    let root = std::env::current_dir().unwrap().join("target");
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join(format!(
        "history-test-{}-{}.db",
        std::process::id(),
        now_ms()
    ));
    let ts = now_ms();
    {
        let db = HistoryDb::open(&path).unwrap();
        {
            let conn = db.conn.lock().unwrap();
            assert_eq!(
                conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))
                    .unwrap(),
                "wal"
            );
            assert_eq!(
                conn.query_row("PRAGMA cache_size", [], |r| r.get::<_, i32>(0))
                    .unwrap(),
                -1024
            );
            assert_eq!(
                conn.query_row("PRAGMA temp_store", [], |r| r.get::<_, i32>(0))
                    .unwrap(),
                1
            );
            assert_eq!(
                conn.query_row("PRAGMA synchronous", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                1
            );
        }
        db.insert_spike(&SpikeSnapshot {
            ts,
            kind: "alert".into(),
            value: 90.,
            summary: "测试".into(),
            top_procs: vec![],
        });
    }
    {
        let db = HistoryDb::open(&path).unwrap();
        let rows = db.spike_snapshots(ts, ts);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].summary, "测试");
    }
    std::fs::remove_file(path).unwrap();
}
