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
    /// GPU 利用率；无 NVIDIA 时为 null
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
pub struct HistorySummary {
    pub avg_cpu: f64,
    pub max_cpu: f64,
    pub max_mem: f64,
    pub avg_mem: f64,
    pub rx_total: i64,
    pub tx_total: i64,
    pub minutes: i64,
}

const RETENTION_DAYS: i64 = 14;

pub struct HistoryDb {
    conn: Mutex<Connection>,
}

impl HistoryDb {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS minute_stats (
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
            CREATE INDEX IF NOT EXISTS idx_minute_stats_ts ON minute_stats(ts);",
        )
        .map_err(|e| e.to_string())?;
        // 清理过期数据
        let cutoff = now_ms() - RETENTION_DAYS * 86_400_000;
        let _ = conn.execute("DELETE FROM minute_stats WHERE ts < ?1", [cutoff]);
        Ok(Self {
            conn: Mutex::new(conn),
        })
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
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
