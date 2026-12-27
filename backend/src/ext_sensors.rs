//! HWiNFO SM2 只读快照。先验证两个区段，再按生产端声明的步长定位读数。
use crate::sampler::{FanSample, TempSample};

#[derive(Default)]
pub struct Readings {
    pub temps: Vec<TempSample>,
    pub fans: Vec<FanSample>,
    pub cpu_power: Option<f64>,
}

#[cfg(any(windows, test))]
fn parse(data: &[u8]) -> Option<Readings> {
    fn word(b: &[u8], i: usize) -> Option<usize> {
        Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
    }
    fn label(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes.split(|&b| b == 0).next().unwrap_or_default())
            .trim()
            .to_string()
    }
    if word(data, 0)? != 0x53695748 {
        return None;
    }
    // SM2 使用 pack(1)，时间戳位于偏移 12，紧跟两组三个 DWORD。
    let (so, ss, sc) = (word(data, 20)?, word(data, 24)?, word(data, 28)?);
    let (ro, rs, rc) = (word(data, 32)?, word(data, 36)?, word(data, 40)?);
    if so < 44
        || ss < 264
        || rs < 316
        || ro < so.checked_add(ss.checked_mul(sc)?)?
        || rc > 32768
        || sc > 8192
    {
        return None;
    }
    let rows = data.get(ro..ro.checked_add(rs.checked_mul(rc)?)?)?;
    let mut out = Readings::default();
    for row in rows.chunks_exact(rs) {
        if word(row, 4)? >= sc {
            continue;
        }
        let value = f64::from_le_bytes(row[284..292].try_into().ok()?);
        if !value.is_finite() {
            continue;
        }
        let original = label(&row[12..140]);
        let label = row
            .get(316..444)
            .map(label)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| label(&row[140..268]));
        let label = if label.is_empty() {
            original.clone()
        } else {
            label
        };
        match word(row, 0)? {
            1 if (0.0..=150.).contains(&value) => out.temps.push(TempSample {
                label,
                celsius: value as f32,
            }),
            3 if (0.0..=u32::MAX as f64).contains(&value) => out.fans.push(FanSample {
                label,
                rpm: value.round() as u32,
            }),
            5 if value >= 0.
                && [&label, &original].iter().any(|name| {
                    let name = name.to_ascii_lowercase();
                    name.contains("cpu package") || name.contains("package power")
                }) =>
            {
                out.cpu_power.get_or_insert(value);
            }
            _ => {}
        }
    }
    Some(out)
}

#[cfg(windows)]
pub fn read() -> Option<Readings> {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Memory::*};
    [r"Global\HWiNFO_SENS_SM2", r"Local\HWiNFO_SENS_SM2"]
        .into_iter()
        .find_map(|name| unsafe {
            let name: Vec<_> = name.encode_utf16().chain([0]).collect();
            let handle = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
            if handle.is_null() {
                return None;
            }
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
            CloseHandle(handle);
            if view.Value.is_null() {
                return None;
            }
            let mut info: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            let mut data = Vec::<u8>::new();
            if VirtualQuery(view.Value, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) != 0
                && info.State == MEM_COMMIT
                && info.Protect == PAGE_READONLY
                && (44..=16 * 1024 * 1024).contains(&info.RegionSize)
                && data.try_reserve_exact(info.RegionSize).is_ok()
            {
                // 不将共享区借用为不可变切片，写端可能同时刷新数据。
                std::ptr::copy_nonoverlapping(
                    view.Value.cast::<u8>(),
                    data.as_mut_ptr(),
                    info.RegionSize,
                );
                data.set_len(info.RegionSize);
            }
            UnmapViewOfFile(view);
            parse(&data)
        })
}

#[cfg(not(windows))]
pub fn read() -> Option<Readings> {
    None
}

#[test]
fn packed_rows_and_bounds() {
    let mut buf = vec![0u8; 308 + 4 * 460];
    for (i, v) in [
        (0, 0x53695748u32),
        (20, 44),
        (24, 264),
        (28, 1),
        (32, 308),
        (36, 460),
        (40, 4),
    ] {
        buf[i..i + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (row, (kind, value)) in buf[308..].as_chunks_mut::<460>().0.iter_mut().zip([
        (1u32, 62.5f64),
        (3, 1300.),
        (5, 54.),
        (1, 155.),
    ]) {
        row[..4].copy_from_slice(&kind.to_le_bytes());
        row[12..23].copy_from_slice(b"CPU Package");
        row[284..292].copy_from_slice(&value.to_le_bytes());
    }
    let readings = parse(&buf).unwrap();
    assert_eq!(readings.temps.len(), 1);
    assert_eq!(readings.fans[0].rpm, 1300);
    assert_eq!(readings.cpu_power, Some(54.));
    assert!(parse(&buf[..buf.len() - 1]).is_none());
    buf[40..44].fill(255);
    assert!(parse(&buf).is_none());
    assert!(parse(&[]).is_none());
}
