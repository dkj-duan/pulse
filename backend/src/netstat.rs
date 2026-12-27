//! 当前 TCP/UDP 连接表（netstat 同源数据），带 PID 归属。

use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnInfo {
    pub protocol: String,
    pub local: String,
    pub remote: String,
    pub state: String,
    pub pid: u32,
}

pub fn get_connections() -> Vec<ConnInfo> {
    let mut out = Vec::new();
    #[cfg(windows)]
    win_impl::collect(&mut out);
    out.sort_by(|a, b| {
        a.protocol
            .cmp(&b.protocol)
            .then(a.local.cmp(&b.local))
    });
    out
}

/// ICMP ping 延迟（毫秒）。host 支持 IPv4 字面量或域名。
#[cfg(windows)]
pub fn icmp_ping(host: &str, timeout_ms: u32) -> Option<f64> {
    use std::ffi::c_void;
    use std::net::ToSocketAddrs;

    use windows_sys::Win32::NetworkManagement::IpHelper::{
        IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY,
    };

    unsafe {
        let handle = IcmpCreateFile();
        if handle.is_null() {
            return None;
        }
        let result = (|| {
            // 目标转 u32（网络字节序）：优先 IPv4 字面量，否则 DNS 解析
            let ip: u32 = match host.parse::<std::net::Ipv4Addr>() {
                Ok(v4) => u32::from_le_bytes(v4.octets()),
                Err(_) => {
                    let sa = format!("{host}:80").to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
                    match sa.ip() {
                        std::net::IpAddr::V4(v4) => u32::from_le_bytes(v4.octets()),
                        _ => return None,
                    }
                }
            };
            let payload = [0xABu8; 8];
            let mut buf = [0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + 32];
            let ret = IcmpSendEcho(
                handle,
                ip,
                payload.as_ptr() as *const c_void,
                payload.len() as u16,
                std::ptr::null(),
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                timeout_ms,
            );
            if ret == 0 {
                return None;
            }
            let reply = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
            // IP_SUCCESS = 0
            if reply.Status == 0 {
                Some(reply.RoundTripTime as f64)
            } else {
                None
            }
        })();
        IcmpCloseHandle(handle);
        result
    }
}

#[cfg(not(windows))]
pub fn icmp_ping(_host: &str, _timeout_ms: u32) -> Option<f64> {
    None
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::ptr::null_mut;

    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6TABLE_OWNER_PID,
        MIB_TCPTABLE_OWNER_PID, MIB_UDP6TABLE_OWNER_PID, MIB_UDPTABLE_OWNER_PID,
        MIB_TCP_STATE_CLOSE_WAIT, MIB_TCP_STATE_CLOSING, MIB_TCP_STATE_CLOSED,
        MIB_TCP_STATE_DELETE_TCB, MIB_TCP_STATE_ESTAB, MIB_TCP_STATE_FIN_WAIT1,
        MIB_TCP_STATE_FIN_WAIT2, MIB_TCP_STATE_LAST_ACK, MIB_TCP_STATE_LISTEN,
        MIB_TCP_STATE_SYN_RCVD, MIB_TCP_STATE_SYN_SENT, MIB_TCP_STATE_TIME_WAIT,
        TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    fn fmt_v4(addr: u32, port_raw: u32) -> String {
        // DWORD 里按内存序存的就是 IP 的 a.b.c.d 四段（小端机器上 to_le_bytes 直接得到原字节）
        let b = addr.to_le_bytes();
        let port = (port_raw & 0xFFFF) as u16;
        format!("{}.{}.{}.{}:{}", b[0], b[1], b[2], b[3], u16::from_be(port))
    }

    fn fmt_v6(addr: &[u8; 16], port_raw: u32) -> String {
        let port = (port_raw & 0xFFFF) as u16;
        let groups: Vec<u16> = addr
            .as_chunks::<2>().0.iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        // RFC 5952 压缩：最长连续零段（至少 2 组）替换为 ::
        let mut best = (usize::MAX, 0usize);
        let mut i = 0;
        while i < groups.len() {
            if groups[i] == 0 {
                let start = i;
                while i < groups.len() && groups[i] == 0 {
                    i += 1;
                }
                let len = i - start;
                if len > 1 && len > best.1 {
                    best = (start, len);
                }
            } else {
                i += 1;
            }
        }
        let body = if best.1 > 1 {
            let (zs, zl) = best;
            let head: String = groups[..zs]
                .iter()
                .map(|g| format!("{:x}", g))
                .collect::<Vec<_>>()
                .join(":");
            let tail: String = groups[zs + zl..]
                .iter()
                .map(|g| format!("{:x}", g))
                .collect::<Vec<_>>()
                .join(":");
            match (head.is_empty(), tail.is_empty()) {
                (true, true) => "::".into(),
                (true, false) => format!("::{tail}"),
                (false, true) => format!("{head}::"),
                (false, false) => format!("{head}::{tail}"),
            }
        } else {
            groups
                .iter()
                .map(|g| format!("{:x}", g))
                .collect::<Vec<_>>()
                .join(":")
        };
        format!("[{body}]:{}", u16::from_be(port))
    }

    fn tcp_state_str(state: i32) -> String {
        match state {
            MIB_TCP_STATE_CLOSED => "CLOSED",
            MIB_TCP_STATE_LISTEN => "LISTENING",
            MIB_TCP_STATE_SYN_SENT => "SYN_SENT",
            MIB_TCP_STATE_SYN_RCVD => "SYN_RCVD",
            MIB_TCP_STATE_ESTAB => "ESTABLISHED",
            MIB_TCP_STATE_FIN_WAIT1 => "FIN_WAIT_1",
            MIB_TCP_STATE_FIN_WAIT2 => "FIN_WAIT_2",
            MIB_TCP_STATE_CLOSE_WAIT => "CLOSE_WAIT",
            MIB_TCP_STATE_CLOSING => "CLOSING",
            MIB_TCP_STATE_LAST_ACK => "LAST_ACK",
            MIB_TCP_STATE_TIME_WAIT => "TIME_WAIT",
            MIB_TCP_STATE_DELETE_TCB => "DELETE_TCB",
            _ => "UNKNOWN",
        }
        .into()
    }

    pub fn collect(out: &mut Vec<ConnInfo>) {
        unsafe {
            collect_tcp(AF_INET as u32, out);
            collect_tcp(AF_INET6 as u32, out);
            collect_udp(AF_INET as u32, out);
            collect_udp(AF_INET6 as u32, out);
        }
    }

    unsafe fn collect_tcp(family: u32, out: &mut Vec<ConnInfo>) {
        unsafe {
            let mut size: u32 = 0;
            let _ = GetExtendedTcpTable(null_mut(), &mut size, 0, family, TCP_TABLE_OWNER_PID_ALL, 0);
            if size == 0 {
                return;
            }
            let mut buf = vec![0u8; size as usize];
            if GetExtendedTcpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                family,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            ) != 0
            {
                return;
            }
            if family == AF_INET as u32 {
                let t = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
                let n = t.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(t.table.as_ptr(), n);
                for r in rows {
                    out.push(ConnInfo {
                        protocol: "TCP".into(),
                        local: fmt_v4(r.dwLocalAddr, r.dwLocalPort),
                        remote: fmt_v4(r.dwRemoteAddr, r.dwRemotePort),
                        state: tcp_state_str(r.dwState as i32),
                        pid: r.dwOwningPid,
                    });
                }
            } else {
                let t = &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
                let n = t.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(t.table.as_ptr(), n);
                for r in rows {
                    out.push(ConnInfo {
                        protocol: "TCP6".into(),
                        local: fmt_v6(&r.ucLocalAddr, r.dwLocalPort),
                        remote: fmt_v6(&r.ucRemoteAddr, r.dwRemotePort),
                        state: tcp_state_str(r.dwState as i32),
                        pid: r.dwOwningPid,
                    });
                }
            }
        }
    }

    unsafe fn collect_udp(family: u32, out: &mut Vec<ConnInfo>) {
        unsafe {
            let mut size: u32 = 0;
            let _ = GetExtendedUdpTable(null_mut(), &mut size, 0, family, UDP_TABLE_OWNER_PID, 0);
            if size == 0 {
                return;
            }
            let mut buf = vec![0u8; size as usize];
            if GetExtendedUdpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                family,
                UDP_TABLE_OWNER_PID,
                0,
            ) != 0
            {
                return;
            }
            if family == AF_INET as u32 {
                let t = &*(buf.as_ptr() as *const MIB_UDPTABLE_OWNER_PID);
                let n = t.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(t.table.as_ptr(), n);
                for r in rows {
                    out.push(ConnInfo {
                        protocol: "UDP".into(),
                        local: fmt_v4(r.dwLocalAddr, r.dwLocalPort),
                        remote: "—".into(),
                        state: "UDP".into(),
                        pid: r.dwOwningPid,
                    });
                }
            } else {
                let t = &*(buf.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID);
                let n = t.dwNumEntries as usize;
                let rows = std::slice::from_raw_parts(t.table.as_ptr(), n);
                for r in rows {
                    out.push(ConnInfo {
                        protocol: "UDP6".into(),
                        local: fmt_v6(&r.ucLocalAddr, r.dwLocalPort),
                        remote: "—".into(),
                        state: "UDP".into(),
                        pid: r.dwOwningPid,
                    });
                }
            }
        }
    }
}
