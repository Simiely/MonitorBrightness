//! 快照编解码（纯逻辑）：把 CCD 原始字节打包 / 还原为内存内回滚快照。

use windows::Win32::Devices::Display::{DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO};

use super::CcdSnapshot;

// ---- 快照编解码（纯逻辑）------------------------------------------------------

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

/// 对应 Python `bytes.fromhex`：忽略空白，非法字符或奇数长度返回 None。
fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for i in (0..cleaned.len()).step_by(2) {
        let hi = (cleaned[i] as char).to_digit(16)?;
        let lo = (cleaned[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

/// 只取数组**前 count 个元素**的原始字节。
///
/// 不能把整个缓冲区都存下来：QueryDisplayConfig 只填真正用到的项并把计数改小，
/// 回滚时按计数重建数组再整段写回会越界写坏堆（Python 实测段错误）。
pub fn ccd_slice_bytes<T>(arr: &[T], count: u32) -> Vec<u8> {
    let n = (count as usize).min(arr.len());
    if n == 0 {
        return Vec::new();
    }
    let byte_len = n * std::mem::size_of::<T>();
    // SAFETY: arr 至少有 n 个 T 元素，按字节读取 n * size_of::<T>() 不越界。
    unsafe { std::slice::from_raw_parts(arr.as_ptr() as *const u8, byte_len) }.to_vec()
}

/// 把 CCD 原始字节打包成内存内回滚快照（用完即弃，绝不落盘）。
pub fn ccd_make_snapshot(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    path_count: u32,
    mode_count: u32,
    target_anchors: &[String],
) -> CcdSnapshot {
    CcdSnapshot {
        path_count,
        mode_count,
        paths_hex: hex_encode(&ccd_slice_bytes(paths, path_count)),
        modes_hex: hex_encode(&ccd_slice_bytes(modes, mode_count)),
        target_anchors: target_anchors.to_vec(),
    }
}

/// 纯校验 + 重建：从快照的十六进制字节还原 paths / modes。
///
/// **长度对不上就返回 Err(-1)**：宁可少一次回滚，也不要越界写坏堆。
pub fn ccd_rebuild_from_snapshot(
    snap: &CcdSnapshot,
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>), i32> {
    let path_n = snap.path_count as usize;
    let mode_n = snap.mode_count as usize;
    let path_bytes = hex_decode(&snap.paths_hex).ok_or(-1)?;
    let mode_bytes = hex_decode(&snap.modes_hex).ok_or(-1)?;
    if path_bytes.len() != std::mem::size_of::<DISPLAYCONFIG_PATH_INFO>() * path_n
        || mode_bytes.len() != std::mem::size_of::<DISPLAYCONFIG_MODE_INFO>() * mode_n
    {
        return Err(-1);
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_n];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_n];
    if !path_bytes.is_empty() {
        // SAFETY: 上面已核对长度恰为 path_n 个元素的字节数，目标缓冲区容量一致。
        unsafe {
            std::ptr::copy_nonoverlapping(
                path_bytes.as_ptr(),
                paths.as_mut_ptr() as *mut u8,
                path_bytes.len(),
            );
        }
    }
    if !mode_bytes.is_empty() {
        // SAFETY: 同上，长度已核对为 mode_n 个元素的字节数。
        unsafe {
            std::ptr::copy_nonoverlapping(
                mode_bytes.as_ptr(),
                modes.as_mut_ptr() as *mut u8,
                mode_bytes.len(),
            );
        }
    }
    Ok((paths, modes))
}

