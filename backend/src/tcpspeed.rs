//! 非管理员的每进程网速:GetPerTcpConnectionEStats 逐连接累计字节差值。
//! 覆盖 TCP(IPv4/IPv6);UDP 不经此路径(管理员下走 ETW 全量)。
//! 无需任何特权。

use std::collections::HashMap;

use windows_sys::Win32::Foundation::NO_ERROR;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetPerTcp6ConnectionEStats, GetPerTcpConnectionEStats, MIB_TCP6ROW,
    MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_LH, MIB_TCPTABLE_OWNER_PID, TCP_ESTATS_DATA_ROD_v0,
    TCP_TABLE_OWNER_PID_ALL, TcpConnectionEstatsData,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

const AF_INET_U: u32 = AF_INET as u32;
const AF_INET6_U: u32 = AF_INET6 as u32;

/// 连接四元组(差值基线键)
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnKey {
    pub a: u128,
    pub b: u128,
    pub pa: u16,
    pub pb: u16,
    pub v6: bool,
}

/// 活动 TCP 连接(四元组 + 归属 PID)
pub struct TcpConn {
    pub key: ConnKey,
    pub pid: u32,
}

fn swap_port(x: u32) -> u16 {
    ((x & 0xff) << 8) as u16 | ((x >> 8) & 0xff) as u16
}

/// 枚举当前所有 TCP 连接(IPv4 + IPv6,含归属 PID)
pub fn tcp_conns() -> Vec<TcpConn> {
    let mut out = Vec::new();
    unsafe {
        collect(AF_INET_U, false, &mut out);
        collect(AF_INET6_U, true, &mut out);
    }
    out
}

unsafe fn collect(family: u32, v6: bool, out: &mut Vec<TcpConn>) {
    unsafe {
        let mut size: u32 = 0;
        let _ = GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            family,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        if size == 0 {
            return;
        }
        let mut buf = vec![0u8; size as usize];
        if GetExtendedTcpTable(
            buf.as_mut_ptr().cast(),
            &mut size,
            0,
            family,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        ) != 0
        {
            return;
        }
        if v6 {
            let t = &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
            let n = t.dwNumEntries as usize;
            let rows = std::slice::from_raw_parts(t.table.as_ptr(), n);
            for r in rows {
                out.push(TcpConn {
                    key: ConnKey {
                        a: u128::from_le_bytes(r.ucLocalAddr),
                        b: u128::from_le_bytes(r.ucRemoteAddr),
                        pa: swap_port(r.dwLocalPort),
                        pb: swap_port(r.dwRemotePort),
                        v6: true,
                    },
                    pid: r.dwOwningPid,
                });
            }
        } else {
            let t = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
            let n = t.dwNumEntries as usize;
            let rows = std::slice::from_raw_parts(t.table.as_ptr(), n);
            for r in rows {
                out.push(TcpConn {
                    key: ConnKey {
                        a: u128::from(r.dwLocalAddr),
                        b: u128::from(r.dwRemoteAddr),
                        pa: swap_port(r.dwLocalPort),
                        pb: swap_port(r.dwRemotePort),
                        v6: false,
                    },
                    pid: r.dwOwningPid,
                });
            }
        }
    }
}
/// 未开启 EStats 采集时部分系统可能返回未初始化高位垃圾值，超过 1 PB 视为无效
const MAX_SANE_TOTAL_BYTES: u64 = 1u64 << 50;
/// 单连接单周期合理速率上限（10 GB/s），用于过滤连接复用/计数器异常跳变
const MAX_SANE_CONN_BPS: u64 = 10 * 1024 * 1024 * 1024;

/// 逐连接读取累计收发字节(DataBytesIn / DataBytesOut)
fn conn_bytes(key: &ConnKey) -> Option<(u64, u64)> {
    let mut rod: TCP_ESTATS_DATA_ROD_v0 = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        if key.v6 {
            let row = MIB_TCP6ROW {
                State: 0,
                LocalAddr: std::mem::transmute::<
                    [u8; 16],
                    windows_sys::Win32::Networking::WinSock::IN6_ADDR,
                >(key.a.to_le_bytes()),
                dwLocalScopeId: 0,
                dwLocalPort: u32::from(key.pa.to_be()),
                RemoteAddr: std::mem::transmute::<
                    [u8; 16],
                    windows_sys::Win32::Networking::WinSock::IN6_ADDR,
                >(key.b.to_le_bytes()),
                dwRemoteScopeId: 0,
                dwRemotePort: u32::from(key.pb.to_be()),
            };
            GetPerTcp6ConnectionEStats(
                &row,
                TcpConnectionEstatsData,
                std::ptr::null_mut(),
                0,
                0,
                std::ptr::null_mut(),
                0,
                0,
                &mut rod as *mut TCP_ESTATS_DATA_ROD_v0 as *mut u8,
                0,
                std::mem::size_of::<TCP_ESTATS_DATA_ROD_v0>() as u32,
            ) == NO_ERROR
        } else {
            let row = MIB_TCPROW_LH {
                Anonymous: windows_sys::Win32::NetworkManagement::IpHelper::MIB_TCPROW_LH_0 {
                    dwState: 0,
                },
                dwLocalAddr: u32::from_ne_bytes(key.a.to_le_bytes()[..4].try_into().ok()?),
                dwLocalPort: u32::from(key.pa.to_be()),
                dwRemoteAddr: u32::from_ne_bytes(key.b.to_le_bytes()[..4].try_into().ok()?),
                dwRemotePort: u32::from(key.pb.to_be()),
            };
            GetPerTcpConnectionEStats(
                &row,
                TcpConnectionEstatsData,
                std::ptr::null_mut(),
                0,
                0,
                std::ptr::null_mut(),
                0,
                0,
                &mut rod as *mut TCP_ESTATS_DATA_ROD_v0 as *mut u8,
                0,
                std::mem::size_of::<TCP_ESTATS_DATA_ROD_v0>() as u32,
            ) == NO_ERROR
        }
    };
    if ok && rod.DataBytesIn <= MAX_SANE_TOTAL_BYTES && rod.DataBytesOut <= MAX_SANE_TOTAL_BYTES {
        Some((rod.DataBytesIn, rod.DataBytesOut))
    } else {
        None
    }
}

/// 采样线程每 tick:每 PID 的 TCP 速率(B/s)写入 app.tcp_bps
pub fn tick(state: &crate::AppState, dt_secs: f64) {
    if crate::nettrace::active() || !state.ui_demand.visible() {
        return;
    }
    let mut totals: HashMap<ConnKey, (u64, u64)> = HashMap::new();
    let mut pids: HashMap<ConnKey, u32> = HashMap::new();
    for c in tcp_conns() {
        if let Some((input, output)) = conn_bytes(&c.key) {
            totals.insert(c.key, (input, output));
            pids.insert(c.key, c.pid);
        }
    }

    let mut prev = state.tcp_prev.lock().unwrap_or_else(|p| p.into_inner());
    let mut bps = state.tcp_bps.lock().unwrap_or_else(|p| p.into_inner());
    bps.clear();
    for (k, (input, output)) in &totals {
        let (pin, pout) = prev.get(k).copied().unwrap_or((*input, *output));
        let din = input.saturating_sub(pin);
        let dout = output.saturating_sub(pout);
        let rx_rate = crate::sampler::rate(din, dt_secs);
        let tx_rate = crate::sampler::rate(dout, dt_secs);
        if rx_rate > MAX_SANE_CONN_BPS || tx_rate > MAX_SANE_CONN_BPS {
            continue;
        }
        let e = bps
            .entry(*pids.get(k).unwrap_or(&0))
            .or_insert((0u64, 0u64));
        e.0 = e.0.saturating_add(rx_rate);
        e.1 = e.1.saturating_add(tx_rate);
    }
    *prev = totals;
}
