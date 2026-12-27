//! 两种导出格式共用一个报告模型，避免 HTML 与 Markdown 数据口径分叉。
use crate::{
    AppState,
    commands::{self, ProcInfo, StaticInfo, fmt_bytes_short as bytes},
    history::{self, AlertEntry, HistorySummary, SpikeSnapshot},
    netstat::ConnInfo,
    sampler::Sample,
    startup::StartupItem,
};
use std::{collections::BTreeMap, fmt::Write, path::Path};
use tauri::{AppHandle, Manager};

struct Report {
    now: i64,
    info: StaticInfo,
    sample: Sample,
    history: HistorySummary,
    spikes: Vec<SpikeSnapshot>,
    alerts: Vec<AlertEntry>,
    procs: Vec<ProcInfo>,
    startup: Vec<StartupItem>,
    services: BTreeMap<String, usize>,
    ports: Vec<ConnInfo>,
}

pub fn export(app: &AppHandle, path: String, format: &str) -> Result<String, String> {
    if !matches!(format, "html" | "md") {
        return Err("报告格式应为 html 或 md".into());
    }
    let state = app.state::<AppState>();
    let now = history::now_ms();
    let sample = commands::get_latest(state.clone()).ok_or("正在等待首次采样，请稍后重试")?;
    let history = commands::get_history_summary(state.clone(), now - 86_400_000);
    let spikes = state
        .history_db
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|db| db.limited_spikes(0, now, 30))
        .unwrap_or_default();
    let alerts = commands::get_alert_log(state.clone(), 50);
    let mut procs = commands::processes(&state, "cpu".into(), Some(true));
    procs.retain(|p| p.pid != 0);
    procs.truncate(15);
    let mut services = BTreeMap::new();
    for svc in commands::get_services() {
        *services.entry(svc.state).or_default() += 1;
    }
    let mut ports: Vec<_> = commands::get_netstat_connections()
        .into_iter()
        .filter(|c| matches!(c.state.as_str(), "LISTENING" | "UDP"))
        .collect();
    ports.sort_by_key(|p| {
        p.local
            .rsplit(':')
            .next()
            .and_then(|s| s.parse::<u16>().ok())
    });
    let report = Report {
        now,
        info: commands::get_system_static(state),
        sample,
        history,
        spikes,
        alerts,
        procs,
        startup: commands::get_startup_items(),
        services,
        ports,
    };
    report.save(Path::new(&path), format)?;
    Ok(path)
}

fn timestamp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}
fn pct(value: impl Into<f64>) -> String {
    format!("{:.1}%", value.into())
}
fn speed(value: u64) -> String {
    format!("{}/s", bytes(value))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace(['\r', '\n'], " ")
}
fn markdown(s: &str) -> String {
    let mut text = String::new();
    for c in escape(s).chars() {
        if matches!(c, '\\' | '|' | '[' | ']' | '*' | '_' | '~' | '\x60') {
            text.push('\\');
        }
        text.push(c);
    }
    text
}

struct Document {
    html: bool,
    text: String,
}
impl Document {
    fn table<const N: usize>(
        &mut self,
        title: &str,
        headers: [&str; N],
        rows: impl IntoIterator<Item = [String; N]>,
    ) {
        let out = &mut self.text;
        let mut rows = rows.into_iter().peekable();
        if self.html {
            let _ = write!(out, "<section><h2>{title}</h2>");
            if rows.peek().is_none() {
                out.push_str("<p>暂无记录</p></section>");
                return;
            }
            out.push_str("<table><thead><tr>");
            for h in headers {
                let _ = write!(out, "<th>{h}</th>");
            }
            out.push_str("</tr></thead><tbody>");
            for row in rows {
                out.push_str("<tr>");
                for cell in row {
                    let _ = write!(out, "<td>{}</td>", escape(&cell));
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table></section>");
        } else {
            let _ = writeln!(out, "\n## {title}\n");
            if rows.peek().is_none() {
                out.push_str("暂无记录\n");
                return;
            }
            let _ = writeln!(
                out,
                "| {} |\n|{}|",
                headers.join(" | "),
                ["---"; N].join("|")
            );
            for row in rows {
                let _ = writeln!(out, "| {} |", row.map(|v| markdown(&v)).join(" | "));
            }
        }
    }
}

impl Report {
    fn render(&self, html: bool) -> String {
        let s = &self.sample;
        let sys = &self.info;
        let h = &self.history;
        let subtitle = format!(
            "{}  ·  {}  ·  Pulse {}",
            sys.host_name,
            timestamp(self.now),
            sys.app_version
        );
        let cards = [
            ("CPU", pct(s.cpu_total), Some(s.cpu_total as f64)),
            ("内存", pct(s.mem_pct()), Some(s.mem_pct())),
            (
                "GPU",
                s.gpu.as_ref().map_or("—".into(), |g| pct(g.util)),
                s.gpu.as_ref().map(|g| g.util as f64),
            ),
            ("活动进程", s.proc_count.to_string(), None),
        ];
        let mut text = String::new();
        if html {
            text.push_str(include_str!("report_header.html"));
            let _ = write!(
                text,
                "<p>{}</p></header><div class=\"cards\">",
                escape(&subtitle)
            );
            for (name, value, usage) in &cards {
                let _ = write!(text, "<article>{name}<strong>{value}</strong>");
                if let Some(v) = usage {
                    let level = if *v < 50. {
                        "low"
                    } else if *v < 80. {
                        "mid"
                    } else {
                        "high"
                    };
                    let _ = write!(
                        text,
                        "<div class=\"track\"><i class=\"{level}\" style=\"width:{v:.1}%\"></i></div>"
                    );
                }
                text.push_str("</article>");
            }
            text.push_str("</div>");
        } else {
            let _ = writeln!(text, "# Pulse · 系统诊断报告\n\n{}\n", markdown(&subtitle));
            for (name, value, _) in &cards {
                let _ = writeln!(text, "- {name} **{value}**");
            }
        }
        let mut doc = Document { html, text };
        let (rx, tx) = s.net();
        let dash = || "—".to_string();
        doc.table(
            "系统快照",
            ["项目", "读数"],
            [
                ["采样时间".into(), timestamp(s.ts as i64)],
                [
                    "系统".into(),
                    format!(
                        "{} · {} · {}",
                        sys.os,
                        sys.kernel,
                        if sys.is_admin {
                            "管理员"
                        } else {
                            "普通权限"
                        }
                    ),
                ],
                [
                    "处理器".into(),
                    format!(
                        "{} · {} 核 / {} 线程 · {} MHz",
                        sys.cpu_brand, sys.physical_cores, sys.logical_cores, s.cpu_freq_mhz
                    ),
                ],
                [
                    "内存".into(),
                    format!(
                        "{} / {} · 提交 {} / {}",
                        bytes(s.mem_used),
                        bytes(s.mem_total),
                        bytes(s.swap_used),
                        bytes(s.swap_total)
                    ),
                ],
                [
                    "选中显卡".into(),
                    s.gpu.as_ref().map(|g| g.name.clone()).unwrap_or_else(dash),
                ],
                [
                    "磁盘".into(),
                    format!(
                        "读 {} · 写 {} · {}",
                        speed(s.disk_read_bps),
                        speed(s.disk_write_bps),
                        s.disk_source
                    ),
                ],
                ["网络".into(), format!("↓ {} · ↑ {}", speed(rx), speed(tx))],
                [
                    "传感器".into(),
                    format!(
                        "{} · CPU 封装功耗 {}",
                        s.sensor_source,
                        s.cpu_power_watts
                            .map(|v| format!("{v:.1} W"))
                            .unwrap_or_else(dash)
                    ),
                ],
                [
                    "运行状态".into(),
                    format!(
                        "{} h {} min · {}",
                        s.uptime_secs / 3600,
                        s.uptime_secs / 60 % 60,
                        s.profile
                    ),
                ],
                [
                    "电池".into(),
                    s.battery
                        .as_ref()
                        .map(|b| {
                            format!(
                                "{}% · {}",
                                b.percent,
                                if b.ac_online {
                                    "外接电源"
                                } else {
                                    "电池供电"
                                }
                            )
                        })
                        .unwrap_or_else(dash),
                ],
            ],
        );
        doc.table(
            "过去 24 小时",
            [
                "记录时长",
                "CPU 均值 / 峰值",
                "内存均值 / 峰值",
                "下载",
                "上传",
            ],
            (h.minutes > 0).then(|| {
                [
                    format!("{} min", h.minutes),
                    format!("{} / {}", pct(h.avg_cpu), pct(h.max_cpu)),
                    format!("{} / {}", pct(h.avg_mem), pct(h.max_mem)),
                    bytes(h.rx_total as u64),
                    bytes(h.tx_total as u64),
                ]
            }),
        );
        doc.table(
            "显卡",
            [
                "设备",
                "来源",
                "占用",
                "显存使用 / 总量",
                "温度",
                "功耗",
                "风扇",
            ],
            s.gpus.iter().map(|g| {
                [
                    g.name.clone(),
                    g.source.into(),
                    pct(g.util),
                    format!(
                        "{} / {}",
                        bytes(g.mem_used),
                        if g.mem_total == 0 {
                            dash()
                        } else {
                            bytes(g.mem_total)
                        }
                    ),
                    if g.temp == 0 {
                        dash()
                    } else {
                        format!("{} °C", g.temp)
                    },
                    if g.power_watts > 0. {
                        format!("{:.1} W", g.power_watts)
                    } else {
                        dash()
                    },
                    g.fan_pct.map(pct).unwrap_or_else(dash),
                ]
            }),
        );
        doc.table(
            "卷与物理磁盘",
            [
                "挂载点",
                "物理盘",
                "类型",
                "可用 / 总量",
                "读",
                "写",
                "活动率",
            ],
            s.disks.iter().map(|d| {
                let metric = |v: String| if d.disk_instance.is_some() { v } else { dash() };
                [
                    format!("{} {}", d.mount, d.name),
                    d.disk_instance.clone().unwrap_or_else(dash),
                    format!("{} {}", d.kind, d.fs),
                    format!("{} / {}", bytes(d.free), bytes(d.total)),
                    metric(speed(d.read_bps)),
                    metric(speed(d.write_bps)),
                    metric(pct(d.active_pct)),
                ]
            }),
        );
        doc.table(
            "温度与风扇",
            ["传感器", "读数"],
            s.temps
                .iter()
                .map(|t| [t.label.clone(), format!("{:.1} °C", t.celsius)])
                .chain(
                    s.fans
                        .iter()
                        .map(|f| [f.label.clone(), format!("{} RPM", f.rpm)]),
                ),
        );
        doc.table(
            "近期尖峰",
            ["时间", "类型", "峰值", "当时热点进程"],
            self.spikes.iter().map(|e| {
                [
                    timestamp(e.ts),
                    e.kind.clone(),
                    e.summary.clone(),
                    e.top_procs
                        .iter()
                        .map(|p| format!("{} ({})", p.name, p.pid))
                        .collect::<Vec<_>>()
                        .join(" · "),
                ]
            }),
        );
        doc.table(
            "进程 · CPU 前 15",
            [
                "进程",
                "PID",
                "发布商",
                "CPU",
                "专用工作集",
                "增长趋势",
                "净增长",
            ],
            self.procs.iter().map(|p| {
                [
                    p.name.clone(),
                    p.pid.to_string(),
                    p.company.clone().unwrap_or_else(dash),
                    pct(p.cpu),
                    bytes(p.mem),
                    match p.mem_trend {
                        "leaking" => "疑似泄漏",
                        "rising" => "上升",
                        _ => "稳定",
                    }
                    .into(),
                    bytes(p.mem_growth_bytes.max(0) as u64),
                ]
            }),
        );
        doc.table(
            "近期告警",
            ["时间", "规则", "消息"],
            self.alerts
                .iter()
                .map(|a| [timestamp(a.ts), a.rule.clone(), a.message.clone()]),
        );
        doc.table(
            "启动项",
            ["名称", "来源", "状态"],
            self.startup.iter().map(|i| {
                [
                    i.name.clone(),
                    i.source.clone(),
                    if i.enabled { "启用" } else { "停用" }.into(),
                ]
            }),
        );
        doc.table(
            "服务状态",
            ["状态", "服务数"],
            self.services
                .iter()
                .map(|(k, v)| [k.clone(), v.to_string()]),
        );
        doc.table(
            "监听端口与 UDP 绑定",
            ["协议", "本地地址", "PID"],
            self.ports
                .iter()
                .map(|c| [c.protocol.clone(), c.local.clone(), c.pid.to_string()]),
        );
        if html {
            doc.text.push_str("</main></body></html>");
        }
        doc.text
    }
    fn save(&self, path: &Path, format: &str) -> Result<(), String> {
        let html = match format {
            "html" => true,
            "md" => false,
            _ => return Err("无效的报告格式".into()),
        };
        std::fs::write(path, self.render(html)).map_err(|e| format!("无法写入诊断报告：{e}"))
    }
}

#[test]
fn standalone_html_and_markdown_export() {
    let info = StaticInfo {
        host_name: "机器 <test>".into(),
        os: "Windows".into(),
        kernel: "10".into(),
        cpu_brand: "CPU".into(),
        physical_cores: 8,
        logical_cores: 16,
        app_version: "2.1".into(),
        is_admin: false,
    };
    let sample = Sample {
        ts: 1,
        mem_total: 100,
        mem_used: 60,
        cpu_total: 83.,
        fans: vec![crate::sampler::FanSample {
            label: "CPU".into(),
            rpm: 1700,
        }],
        ..Default::default()
    };
    let history = HistorySummary {
        avg_cpu: 14.,
        max_cpu: 80.,
        avg_mem: 60.,
        max_mem: 78.,
        rx_total: 1048576,
        tx_total: 1024,
        minutes: 325,
    };
    let alerts = vec![AlertEntry {
        ts: 1,
        rule: "cpu".into(),
        message: "<script>alert(1)</script>|[link](url)".into(),
    }];
    let spikes = vec![SpikeSnapshot::new(
        &sample,
        "cpu",
        83.,
        "CPU 峰值 83%".into(),
    )];
    let r = Report {
        now: 1,
        info,
        sample,
        history,
        alerts,
        spikes,
        procs: Vec::new(),
        startup: Vec::new(),
        services: BTreeMap::new(),
        ports: Vec::new(),
    };
    let base = Path::new("target").join(format!("pulse-test-report-{}", std::process::id()));
    assert!(r.save(&base, "pdf").is_err());
    for format in ["html", "md"] {
        let path = base.with_extension(format);
        r.save(&path, format).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        for key in [
            "CPU 峰值 83%",
            "1700 RPM",
            "325 min",
            "&lt;script&gt;",
            "监听端口",
            "启动项",
            "进程 · CPU 前 15",
        ] {
            assert!(text.contains(key), "{key}");
        }
        assert!(!text.contains("<script>"));
        if format == "html" {
            assert!(text.starts_with("<!doctype html>") && text.ends_with("</html>"));
            assert!(text.contains("<style>") && text.contains("class=\"high\""));
        } else {
            assert!(text.starts_with("# Pulse") && text.contains(r"\|\[link\]"));
        }
    }
}
